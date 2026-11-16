use crate::language::{text, Language};
use crate::material_card;
use app_core::ccleaner_rule_manager::CcleanerRuleManagementProvider;
use app_core::ccleaner_rules::{
    apply_saved_rule_state, build_saved_rule_state, ccleaner_rule_identity,
    parse_rule_pack_for_import, serialize_rule_pack, visible_builtin_ccleaner_rules, CcleanerRule,
    CcleanerRuleManagerPreferences, CleanupRuleKind, MAX_RULE_PACK_BYTES,
};
use app_material::ThemeMode;
use eframe::egui;
use std::io::{Read, Write};
use std::sync::Arc;
use tempfile::Builder;

pub(super) struct CcleanerRuleManagerPanel {
    provider: Arc<dyn CcleanerRuleManagementProvider>,
    builtin_rules: Vec<CcleanerRule>,
    custom_rules: Vec<CcleanerRule>,
    preferences: CcleanerRuleManagerPreferences,
    query: String,
    new_name: String,
    new_path: String,
    new_note: String,
    new_pattern: String,
    new_kind: CleanupRuleKind,
    editing_rule: Option<CcleanerRule>,
    pending_delete: Option<CcleanerRule>,
    error: Option<String>,
    load_failed: bool,
    notice: Option<String>,
    import_result: Option<(usize, usize)>,
    dirty: bool,
}

impl CcleanerRuleManagerPanel {
    pub(super) fn new(
        provider: Arc<dyn CcleanerRuleManagementProvider>,
        builtin_rules: Vec<CcleanerRule>,
        custom_rules: Vec<CcleanerRule>,
        preferences: CcleanerRuleManagerPreferences,
        load_error: Option<String>,
    ) -> Self {
        let load_failed = load_error.is_some();
        Self {
            provider,
            builtin_rules,
            custom_rules,
            preferences,
            query: String::new(),
            new_name: String::new(),
            new_path: String::new(),
            new_note: String::new(),
            new_pattern: "*.tmp".to_owned(),
            new_kind: CleanupRuleKind::Directory,
            editing_rule: None,
            pending_delete: None,
            error: load_error,
            load_failed,
            notice: None,
            import_result: None,
            dirty: false,
        }
    }

    pub(super) fn set_custom_rules(&mut self, rules: Vec<CcleanerRule>) {
        self.custom_rules = rules;
        self.editing_rule = None;
        self.error = None;
        self.notice = Some("rule_manager_import_refreshed".to_owned());
        self.import_result = None;
        self.dirty = false;
    }

    pub(super) fn rules(&self) -> (Vec<CcleanerRule>, Vec<CcleanerRule>) {
        (
            visible_builtin_ccleaner_rules(&self.builtin_rules, &self.preferences),
            self.custom_rules.clone(),
        )
    }

    pub(super) fn can_execute(&self) -> bool {
        !self.load_failed && !self.dirty
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
        operations_busy: bool,
    ) -> bool {
        let mut changed = false;
        let mut save_requested = false;
        let mut import_requested = false;
        let mut export_requested = false;
        let deleted_builtin_rule_identities = self
            .preferences
            .deleted_builtin_rule_identities
            .iter()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>();
        material_card(ui, theme, |ui| {
            ui.heading(text(language, "rule_manager_title"));
            ui.label(text(language, "rule_manager_description"));
            if let Some(error) = &self.error {
                ui.colored_label(app_material::error(), error);
            }
            if let Some(notice) = &self.notice {
                ui.colored_label(app_material::success(), text(language, notice));
            }
            if self.load_failed {
                ui.small(text(language, "rule_manager_load_failed_read_only"));
                return;
            }
            if operations_busy {
                ui.small(text(language, "rule_manager_other_operation_busy"));
                return;
            }
            if let Some((added, skipped)) = self.import_result {
                let added = added.to_string();
                let skipped = skipped.to_string();
                ui.colored_label(
                    app_material::success(),
                    text(language, "rule_manager_import_result")
                        .replace("{added}", &added)
                        .replace("{skipped}", &skipped),
                );
            }
            if self.dirty
                && ui
                    .button(text(language, "rule_manager_save_retry"))
                    .clicked()
            {
                save_requested = true;
            }

            let mut protect_builtin_rules = self.preferences.protect_builtin_rules;
            if ui
                .checkbox(
                    &mut protect_builtin_rules,
                    text(language, "rule_manager_protect_builtin"),
                )
                .changed()
            {
                self.preferences.protect_builtin_rules = protect_builtin_rules;
                changed = true;
            }
            if !self.preferences.deleted_builtin_rule_identities.is_empty()
                && ui
                    .button(text(language, "rule_manager_restore_builtin"))
                    .clicked()
            {
                self.preferences.deleted_builtin_rule_identities.clear();
                changed = true;
            }

            ui.horizontal(|ui| {
                ui.label(text(language, "rule_manager_filter"));
                ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .hint_text(text(language, "rule_manager_filter_hint"))
                        .desired_width(260.0),
                );
                let visible_rule_count = self
                    .builtin_rules
                    .iter()
                    .filter(|rule| {
                        !deleted_builtin_rule_identities.contains(&ccleaner_rule_identity(rule))
                    })
                    .chain(&self.custom_rules)
                    .filter(|rule| matches_query(rule, &self.query))
                    .count();
                let all_enabled = visible_rule_count > 0
                    && self
                        .builtin_rules
                        .iter()
                        .filter(|rule| {
                            !deleted_builtin_rule_identities.contains(&ccleaner_rule_identity(rule))
                        })
                        .chain(&self.custom_rules)
                        .filter(|rule| matches_query(rule, &self.query))
                        .all(|rule| rule.enabled);
                let toggle_key = if all_enabled {
                    "rule_manager_disable_all"
                } else {
                    "rule_manager_enable_all"
                };
                if ui
                    .add_enabled(
                        visible_rule_count > 0,
                        egui::Button::new(text(language, toggle_key)),
                    )
                    .clicked()
                {
                    let enabled = !all_enabled;
                    for rule in self
                        .builtin_rules
                        .iter_mut()
                        .filter(|rule| {
                            !deleted_builtin_rule_identities.contains(&ccleaner_rule_identity(rule))
                        })
                        .chain(self.custom_rules.iter_mut())
                        .filter(|rule| matches_query(rule, &self.query))
                    {
                        rule.enabled = enabled;
                    }
                    changed = true;
                }
                let builtins = self
                    .builtin_rules
                    .iter()
                    .filter(|rule| {
                        !deleted_builtin_rule_identities.contains(&ccleaner_rule_identity(rule))
                    })
                    .count()
                    .to_string();
                let custom = self.custom_rules.len().to_string();
                ui.label(
                    text(language, "rule_manager_counts")
                        .replace("{builtin}", &builtins)
                        .replace("{custom}", &custom),
                );
            });

            ui.horizontal(|ui| {
                if ui.button(text(language, "rule_manager_import")).clicked() {
                    import_requested = true;
                }
                if ui.button(text(language, "rule_manager_export")).clicked() {
                    export_requested = true;
                }
            });

            ui.separator();
            egui::ScrollArea::vertical()
                .id_salt("ccleaner_rule_manager_rows")
                .max_height(420.0)
                .show(ui, |ui| {
                    egui::Grid::new("ccleaner_rule_manager_grid")
                        .striped(true)
                        .show(ui, |ui| {
                            ui.strong(text(language, "rule_manager_enabled"));
                            ui.strong(text(language, "rule_manager_name"));
                            ui.strong(text(language, "rule_manager_path"));
                            ui.strong(text(language, "rule_manager_type"));
                            ui.strong(text(language, "rule_manager_note"));
                            ui.strong(text(language, "rule_manager_actions"));
                            ui.end_row();

                            let visible_builtin_indices = self
                                .builtin_rules
                                .iter()
                                .enumerate()
                                .filter(|(_, rule)| {
                                    !deleted_builtin_rule_identities
                                        .contains(&ccleaner_rule_identity(rule))
                                        && matches_query(rule, &self.query)
                                })
                                .map(|(index, _)| index)
                                .collect::<Vec<_>>();
                            let mut builtin_move_request = None;
                            let mut builtin_delete_request = None;
                            let builtin_count = visible_builtin_indices.len();
                            let protect_builtin_rules = self.preferences.protect_builtin_rules;
                            for (visible_index, index) in
                                visible_builtin_indices.iter().copied().enumerate()
                            {
                                let rule = &mut self.builtin_rules[index];
                                if ui.checkbox(&mut rule.enabled, "").changed() {
                                    changed = true;
                                }
                                ui.label(&rule.name);
                                ui.label(&rule.path).on_hover_text(&rule.path);
                                ui.label(kind_label(language, rule.kind));
                                ui.label(&rule.note).on_hover_text(&rule.note);
                                ui.horizontal(|ui| {
                                    if ui.small_button("↑").clicked() && visible_index > 0 {
                                        builtin_move_request = Some((
                                            index,
                                            visible_builtin_indices[visible_index - 1],
                                        ));
                                    }
                                    if ui.small_button("↓").clicked()
                                        && visible_index + 1 < builtin_count
                                    {
                                        builtin_move_request = Some((
                                            index,
                                            visible_builtin_indices[visible_index + 1],
                                        ));
                                    }
                                    if ui
                                        .add_enabled(
                                            !protect_builtin_rules,
                                            egui::Button::new(text(
                                                language,
                                                "rule_manager_delete",
                                            )),
                                        )
                                        .clicked()
                                    {
                                        builtin_delete_request = Some(rule.clone());
                                    }
                                    ui.weak(text(language, "rule_manager_builtin"));
                                });
                                ui.end_row();
                            }
                            if let Some((from, to)) = builtin_move_request {
                                self.builtin_rules.swap(from, to);
                                changed = true;
                            }
                            if let Some(rule) = builtin_delete_request {
                                self.pending_delete = Some(rule);
                            }

                            let mut move_request = None;
                            let mut edit_request = None;
                            let custom_count = self.custom_rules.len();
                            for (index, rule) in self.custom_rules.iter_mut().enumerate() {
                                if !matches_query(rule, &self.query) {
                                    continue;
                                }
                                if ui.checkbox(&mut rule.enabled, "").changed() {
                                    changed = true;
                                }
                                ui.label(&rule.name);
                                ui.label(&rule.path).on_hover_text(&rule.path);
                                ui.label(kind_label(language, rule.kind));
                                ui.label(&rule.note).on_hover_text(&rule.note);
                                ui.horizontal(|ui| {
                                    if ui.small_button("↑").clicked() && index > 0 {
                                        move_request = Some((index, index - 1));
                                    }
                                    if ui.small_button("↓").clicked() && index + 1 < custom_count
                                    {
                                        move_request = Some((index, index + 1));
                                    }
                                    if ui
                                        .small_button(text(language, "rule_manager_edit"))
                                        .clicked()
                                    {
                                        edit_request = Some(rule.clone());
                                    }
                                    if ui
                                        .small_button(text(language, "rule_manager_delete"))
                                        .clicked()
                                    {
                                        self.pending_delete = Some(rule.clone());
                                    }
                                });
                                ui.end_row();
                            }
                            if let Some((from, to)) = move_request {
                                self.custom_rules.swap(from, to);
                                changed = true;
                            }
                            if let Some(rule) = edit_request {
                                self.begin_edit(rule);
                            }
                        });
                });

            ui.separator();
            let form_title = if self.editing_rule.is_some() {
                "rule_manager_edit_title"
            } else {
                "rule_manager_add_title"
            };
            ui.strong(text(language, form_title));
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_name)
                        .hint_text(text(language, "rule_manager_name_hint"))
                        .desired_width(150.0),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_path)
                        .hint_text(text(language, "rule_manager_path_hint"))
                        .desired_width(260.0),
                );
                if ui.button(text(language, "rule_manager_browse")).clicked() {
                    let selected = match self.new_kind {
                        CleanupRuleKind::Directory | CleanupRuleKind::Glob => {
                            rfd::FileDialog::new().pick_folder()
                        }
                        CleanupRuleKind::File => rfd::FileDialog::new().pick_file(),
                    };
                    if let Some(path) = selected {
                        self.new_path = path.to_string_lossy().into_owned();
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("ccleaner_rule_manager_new_kind")
                    .selected_text(kind_label(language, self.new_kind))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.new_kind,
                            CleanupRuleKind::Directory,
                            text(language, "rule_manager_kind_directory"),
                        );
                        ui.selectable_value(
                            &mut self.new_kind,
                            CleanupRuleKind::File,
                            text(language, "rule_manager_kind_file"),
                        );
                        ui.selectable_value(
                            &mut self.new_kind,
                            CleanupRuleKind::Glob,
                            text(language, "rule_manager_kind_glob"),
                        );
                    });
                if self.new_kind == CleanupRuleKind::Glob {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_pattern)
                            .hint_text(text(language, "rule_manager_pattern_hint"))
                            .desired_width(180.0),
                    );
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_note)
                        .hint_text(text(language, "rule_manager_note_hint"))
                        .desired_width(220.0),
                );
                let save_label = if self.editing_rule.is_some() {
                    "rule_manager_save_edit"
                } else {
                    "rule_manager_add"
                };
                if ui.button(text(language, save_label)).clicked() {
                    match self.build_custom_rule(language) {
                        Ok(rule) => {
                            if let Some(original) = self.editing_rule.clone() {
                                if let Some(index) = self
                                    .custom_rules
                                    .iter()
                                    .position(|existing| same_identity(existing, &original))
                                {
                                    self.custom_rules[index] = rule;
                                    self.clear_edit_form();
                                    changed = true;
                                } else {
                                    self.error = Some(
                                        text(language, "rule_manager_error_edit_missing")
                                            .to_owned(),
                                    );
                                }
                            } else {
                                self.custom_rules.push(rule);
                                self.clear_edit_form();
                                changed = true;
                            }
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
                if self.editing_rule.is_some()
                    && ui
                        .button(text(language, "rule_manager_cancel_edit"))
                        .clicked()
                {
                    self.clear_edit_form();
                }
            });
        });

        if self.show_delete_confirmation(ui.ctx(), language) {
            changed = true;
        }
        if import_requested && self.import_rules(language) {
            changed = true;
        }
        if export_requested {
            self.export_rules(language);
        }
        if changed {
            self.dirty = true;
            self.persist();
        } else if save_requested {
            self.persist();
        }
        changed
    }

    fn build_custom_rule(&self, language: Language) -> Result<CcleanerRule, String> {
        let name = self.new_name.trim();
        let path = self.new_path.trim();
        let note = self.new_note.trim();
        let pattern = self.new_pattern.trim();
        if name.is_empty() || path.is_empty() {
            return Err(text(language, "rule_manager_error_name_path").to_owned());
        }
        if name.len() > 256 || path.len() > 4096 || note.len() > 1024 || pattern.len() > 256 {
            return Err(text(language, "rule_manager_error_length").to_owned());
        }
        if [name, path, note, pattern]
            .iter()
            .any(|value| value.contains('\0'))
        {
            return Err(text(language, "rule_manager_error_control").to_owned());
        }
        if self.new_kind == CleanupRuleKind::Glob && pattern.is_empty() {
            return Err(text(language, "rule_manager_error_pattern").to_owned());
        }
        let rule = CcleanerRule {
            name: name.to_owned(),
            path: path.to_owned(),
            kind: self.new_kind,
            enabled: true,
            is_custom: true,
            note: if note.is_empty() {
                text(language, "rule_manager_custom_note").to_owned()
            } else {
                note.to_owned()
            },
            pattern: if self.new_kind == CleanupRuleKind::Glob {
                pattern.to_owned()
            } else {
                String::new()
            },
        };
        if self
            .builtin_rules
            .iter()
            .chain(&self.custom_rules)
            .any(|existing| {
                !self
                    .editing_rule
                    .as_ref()
                    .is_some_and(|editing| same_identity(existing, editing))
                    && same_identity(existing, &rule)
            })
        {
            return Err(text(language, "rule_manager_error_duplicate").to_owned());
        }
        Ok(rule)
    }

    fn begin_edit(&mut self, rule: CcleanerRule) {
        self.new_name.clone_from(&rule.name);
        self.new_path.clone_from(&rule.path);
        self.new_note.clone_from(&rule.note);
        self.new_pattern.clone_from(&rule.pattern);
        self.new_kind = rule.kind;
        self.editing_rule = Some(rule);
        self.error = None;
    }

    fn clear_edit_form(&mut self) {
        self.new_name.clear();
        self.new_path.clear();
        self.new_note.clear();
        self.new_pattern = "*.tmp".to_owned();
        self.new_kind = CleanupRuleKind::Directory;
        self.editing_rule = None;
        self.error = None;
    }

    fn show_delete_confirmation(&mut self, context: &egui::Context, language: Language) -> bool {
        let Some(rule) = self.pending_delete.clone() else {
            return false;
        };
        let mut confirmed = false;
        let mut cancelled = false;
        egui::Window::new(text(language, "rule_manager_delete_title"))
            .id(egui::Id::new("ccleaner_rule_manager_delete"))
            .collapsible(false)
            .resizable(false)
            .show(context, |ui| {
                ui.label(text(language, "rule_manager_delete_confirm"));
                ui.strong(&rule.name);
                ui.horizontal(|ui| {
                    if ui.button(text(language, "rule_manager_confirm")).clicked() {
                        confirmed = true;
                    }
                    if ui.button(text(language, "rule_manager_cancel")).clicked() {
                        cancelled = true;
                    }
                });
            });
        if cancelled {
            self.pending_delete = None;
            return false;
        }
        if confirmed {
            if rule.is_custom {
                if let Some(index) = self
                    .custom_rules
                    .iter()
                    .position(|candidate| candidate == &rule)
                {
                    self.custom_rules.remove(index);
                }
            } else if self.preferences.protect_builtin_rules {
                self.error = Some(text(language, "rule_manager_builtin_protected").to_owned());
                self.notice = None;
                self.pending_delete = None;
                return false;
            } else {
                let identity = ccleaner_rule_identity(&rule);
                if !self
                    .preferences
                    .deleted_builtin_rule_identities
                    .contains(&identity)
                {
                    self.preferences
                        .deleted_builtin_rule_identities
                        .push(identity);
                }
            }
            if self
                .editing_rule
                .as_ref()
                .is_some_and(|editing| same_identity(editing, &rule))
            {
                self.clear_edit_form();
            }
            self.pending_delete = None;
            return true;
        }
        false
    }

    fn persist(&mut self) {
        match self.provider.save_rule_set(
            &self.builtin_rules,
            &self.custom_rules,
            &self.preferences,
        ) {
            Ok(()) => {
                self.error = None;
                self.notice = Some("rule_manager_saved".to_owned());
                self.dirty = false;
            }
            Err(error) => {
                self.error = Some(error);
                self.notice = None;
                self.dirty = true;
            }
        }
    }

    fn import_rules(&mut self, language: Language) -> bool {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("JSON", &["json"])
            .pick_file()
        else {
            return false;
        };
        let result = (|| {
            let metadata = std::fs::symlink_metadata(&path)
                .map_err(|error| format!("无法读取规则文件状态：{error}"))?;
            if !metadata.is_file()
                || metadata.file_type().is_symlink()
                || metadata.len() > MAX_RULE_PACK_BYTES as u64
            {
                return Err("规则文件必须是 4 MiB 内的普通文件。".to_owned());
            }
            let file =
                std::fs::File::open(&path).map_err(|error| format!("无法打开规则文件：{error}"))?;
            let mut bytes = Vec::new();
            file.take(MAX_RULE_PACK_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|error| format!("无法读取规则文件：{error}"))?;
            if bytes.len() > MAX_RULE_PACK_BYTES {
                return Err("规则文件超过 4 MiB 大小限制。".to_owned());
            }
            let json = std::str::from_utf8(&bytes)
                .map_err(|error| format!("规则文件不是有效的 UTF-8：{error}"))?;
            let (incoming, saved_state, parser_skipped) =
                parse_rule_pack_for_import(json).map_err(|error| error.to_string())?;

            let old_builtins = self.builtin_rules.clone();
            let old_custom = self.custom_rules.clone();
            let mut all_rules = old_builtins
                .iter()
                .chain(&old_custom)
                .cloned()
                .collect::<Vec<_>>();
            let mut identities = all_rules
                .iter()
                .map(identity_key)
                .collect::<std::collections::BTreeSet<_>>();
            let mut added = 0;
            let mut skipped = parser_skipped;
            for mut rule in incoming {
                rule.is_custom = true;
                if identities.insert(identity_key(&rule)) {
                    all_rules.push(rule);
                    added += 1;
                } else {
                    skipped += 1;
                }
            }
            if let Some(state) = saved_state.as_ref() {
                apply_saved_rule_state(&mut all_rules, state);
            }
            self.builtin_rules = all_rules
                .iter()
                .filter(|rule| !rule.is_custom)
                .cloned()
                .collect();
            self.custom_rules = all_rules
                .into_iter()
                .filter(|rule| rule.is_custom)
                .collect();
            let changed = old_builtins != self.builtin_rules || old_custom != self.custom_rules;
            self.import_result = Some((added, skipped));
            self.error = None;
            if changed {
                self.notice = None;
            } else {
                self.notice = Some("rule_manager_import_no_change".to_owned());
            }
            let _ = language;
            Ok(changed)
        })();

        match result {
            Ok(changed) => changed,
            Err(error) => {
                self.error = Some(error);
                self.notice = None;
                self.import_result = None;
                false
            }
        }
    }

    fn export_rules(&mut self, language: Language) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("JSON", &["json"])
            .set_file_name("CleanRules.json")
            .save_file()
        else {
            return;
        };
        let result = (|| {
            let mut payload: serde_json::Value = serde_json::from_str(
                &serialize_rule_pack(&self.custom_rules).map_err(|error| error.to_string())?,
            )
            .map_err(|error| format!("无法读取导出规则数据：{error}"))?;
            let all_rules = self
                .builtin_rules
                .iter()
                .chain(&self.custom_rules)
                .cloned()
                .collect::<Vec<_>>();
            payload["state"] = build_saved_rule_state(&all_rules);
            let bytes = serde_json::to_vec_pretty(&payload)
                .map_err(|error| format!("无法生成规则导出文件：{error}"))?;
            write_rule_export(&path, &bytes)
        })();
        match result {
            Ok(()) => {
                self.error = None;
                self.notice = Some("rule_manager_exported".to_owned());
            }
            Err(error) => {
                self.error = Some(error);
                self.notice = None;
            }
        }
        let _ = language;
    }
}

fn matches_query(rule: &CcleanerRule, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || rule.name.to_lowercase().contains(&query)
        || rule.path.to_lowercase().contains(&query)
        || rule.note.to_lowercase().contains(&query)
}

fn same_identity(left: &CcleanerRule, right: &CcleanerRule) -> bool {
    left.name == right.name
        && left.path == right.path
        && left.kind == right.kind
        && left.pattern == right.pattern
}

fn identity_key(rule: &CcleanerRule) -> String {
    format!(
        "{}\0{}\0{}\0{}",
        rule.name,
        rule.path,
        rule.kind.as_str(),
        rule.pattern
    )
}

fn write_rule_export(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "无法解析规则导出目录。".to_owned())?;
    let mut temporary = Builder::new()
        .prefix(".ccleaner-rule-export-")
        .tempfile_in(parent)
        .map_err(|error| format!("无法创建规则导出临时文件：{error}"))?;
    temporary
        .write_all(bytes)
        .and_then(|()| temporary.as_file().sync_all())
        .map_err(|error| format!("无法写入规则导出文件：{error}"))?;
    temporary
        .persist(path)
        .map_err(|error| format!("无法发布规则导出文件：{}", error.error))?;
    Ok(())
}

fn kind_label(language: Language, kind: CleanupRuleKind) -> &'static str {
    text(
        language,
        match kind {
            CleanupRuleKind::Directory => "rule_manager_kind_directory",
            CleanupRuleKind::File => "rule_manager_kind_file",
            CleanupRuleKind::Glob => "rule_manager_kind_glob",
        },
    )
}
