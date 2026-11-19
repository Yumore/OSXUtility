use crate::activity_task_handle::ActivityTaskHandle;
use crate::language::{text, Language};
use crate::material_card;
use app_core::ccleaner_rule_manager::CcleanerRuleManagementProvider;
use app_core::ccleaner_rules::{
    apply_saved_rule_state, build_ccleaner_rule_type_order, build_saved_rule_state,
    ccleaner_rule_identity, merge_ccleaner_rule_sets, normalize_ccleaner_rule_type_order,
    parse_rule_pack_for_import, serialize_rule_pack, visible_builtin_ccleaner_rules, CcleanerRule,
    CcleanerRuleManagerPreferences, CleanupRuleKind, MAX_RULE_PACK_BYTES,
};
use app_material::ThemeMode;
use eframe::egui;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::Arc;
use tempfile::Builder;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum RuleManagerDisplaySort {
    #[default]
    Manual,
    Name,
    Path,
    Size,
}

pub(super) struct CcleanerRuleManagerPanel {
    provider: Arc<dyn CcleanerRuleManagementProvider>,
    activity_tasks: ActivityTaskHandle,
    builtin_rules: Vec<CcleanerRule>,
    custom_rules: Vec<CcleanerRule>,
    preferences: CcleanerRuleManagerPreferences,
    query: String,
    display_sort: RuleManagerDisplaySort,
    size_sort_ascending: bool,
    enabled_range_anchor: Option<String>,
    new_name: String,
    new_path: String,
    new_note: String,
    new_pattern: String,
    new_kind: CleanupRuleKind,
    editing_rule: Option<CcleanerRule>,
    pending_delete: Option<CcleanerRule>,
    pending_reset: bool,
    error: Option<String>,
    load_failed: bool,
    notice: Option<String>,
    path_action_notice: Option<Result<(), String>>,
    import_result: Option<(usize, usize)>,
    dirty: bool,
}

impl CcleanerRuleManagerPanel {
    pub(super) fn new(
        provider: Arc<dyn CcleanerRuleManagementProvider>,
        activity_tasks: ActivityTaskHandle,
        builtin_rules: Vec<CcleanerRule>,
        custom_rules: Vec<CcleanerRule>,
        mut preferences: CcleanerRuleManagerPreferences,
        load_error: Option<String>,
    ) -> Self {
        let load_failed = load_error.is_some();
        preferences.rule_type_order = normalize_ccleaner_rule_type_order(
            &preferences.rule_type_order,
            builtin_rules.len(),
            custom_rules.len(),
        );
        Self {
            provider,
            activity_tasks,
            builtin_rules,
            custom_rules,
            preferences,
            query: String::new(),
            display_sort: RuleManagerDisplaySort::Manual,
            size_sort_ascending: false,
            enabled_range_anchor: None,
            new_name: String::new(),
            new_path: String::new(),
            new_note: String::new(),
            new_pattern: "*.tmp".to_owned(),
            new_kind: CleanupRuleKind::Directory,
            editing_rule: None,
            pending_delete: None,
            pending_reset: false,
            error: load_error,
            load_failed,
            notice: None,
            path_action_notice: None,
            import_result: None,
            dirty: false,
        }
    }

    pub(super) fn set_imported_rule_set(
        &mut self,
        builtin_rules: Option<Vec<CcleanerRule>>,
        rules: Vec<CcleanerRule>,
        rule_type_order: Option<Vec<bool>>,
    ) {
        let previous_count = self.custom_rules.len();
        if let Some(builtin_rules) = builtin_rules {
            self.builtin_rules = builtin_rules;
        }
        self.custom_rules = rules;
        if let Some(rule_type_order) = rule_type_order {
            self.preferences.rule_type_order = normalize_ccleaner_rule_type_order(
                &rule_type_order,
                self.builtin_rules.len(),
                self.custom_rules.len(),
            );
        } else if self.custom_rules.len() >= previous_count {
            self.preferences
                .rule_type_order
                .extend(std::iter::repeat(true).take(self.custom_rules.len() - previous_count));
        }
        self.reconcile_rule_type_order();
        self.enabled_range_anchor = None;
        self.editing_rule = None;
        self.error = None;
        self.notice = None;
        self.import_result = None;
        self.dirty = true;
        let saved = self.persist().is_ok();
        if saved {
            self.notice = Some("rule_manager_import_refreshed".to_owned());
        }
    }

    pub(super) fn rules(&self) -> (Vec<CcleanerRule>, Vec<CcleanerRule>) {
        (
            visible_builtin_ccleaner_rules(&self.builtin_rules, &self.preferences),
            self.custom_rules.clone(),
        )
    }

    pub(super) fn ordered_rules(&self) -> Vec<CcleanerRule> {
        let deleted = self
            .preferences
            .deleted_builtin_rule_identities
            .iter()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>();
        merge_ccleaner_rule_sets(
            &self.builtin_rules,
            &self.custom_rules,
            &self.preferences.rule_type_order,
        )
        .into_iter()
        .filter(|rule| rule.is_custom || !deleted.contains(&ccleaner_rule_identity(rule)))
        .collect()
    }

    fn rule_at(&self, is_custom: bool, index: usize) -> &CcleanerRule {
        if is_custom {
            &self.custom_rules[index]
        } else {
            &self.builtin_rules[index]
        }
    }

    fn ordered_rule_indices(&self) -> Vec<(bool, usize)> {
        let mut builtin_index = 0;
        let mut custom_index = 0;
        let mut indices = Vec::with_capacity(self.builtin_rules.len() + self.custom_rules.len());
        for is_custom in &self.preferences.rule_type_order {
            if *is_custom {
                if custom_index < self.custom_rules.len() {
                    indices.push((true, custom_index));
                    custom_index += 1;
                }
            } else if builtin_index < self.builtin_rules.len() {
                indices.push((false, builtin_index));
                builtin_index += 1;
            }
        }
        indices.extend((builtin_index..self.builtin_rules.len()).map(|index| (false, index)));
        indices.extend((custom_index..self.custom_rules.len()).map(|index| (true, index)));
        indices
    }

    fn reconcile_rule_type_order(&mut self) {
        self.preferences.rule_type_order = normalize_ccleaner_rule_type_order(
            &self.preferences.rule_type_order,
            self.builtin_rules.len(),
            self.custom_rules.len(),
        );
    }

    fn swap_ordered_rules(&mut self, from: usize, to: usize) {
        let mut rules = merge_ccleaner_rule_sets(
            &self.builtin_rules,
            &self.custom_rules,
            &self.preferences.rule_type_order,
        );
        if from >= rules.len() || to >= rules.len() {
            return;
        }
        rules.swap(from, to);
        self.builtin_rules = rules
            .iter()
            .filter(|rule| !rule.is_custom)
            .cloned()
            .collect();
        self.custom_rules = rules
            .iter()
            .filter(|rule| rule.is_custom)
            .cloned()
            .collect();
        self.preferences.rule_type_order = build_ccleaner_rule_type_order(&rules);
    }

    fn move_ordered_rule_to(&mut self, identity: &str, destination_child: usize) -> bool {
        let mut rules = merge_ccleaner_rule_sets(
            &self.builtin_rules,
            &self.custom_rules,
            &self.preferences.rule_type_order,
        );
        let Some(from) = rules
            .iter()
            .position(|rule| ccleaner_rule_identity(rule) == identity)
        else {
            return false;
        };
        if destination_child > rules.len()
            || destination_child == from
            || destination_child == from + 1
        {
            return false;
        }

        let rule = rules.remove(from);
        let destination = if destination_child > from {
            destination_child - 1
        } else {
            destination_child
        };
        rules.insert(destination, rule);
        self.builtin_rules = rules
            .iter()
            .filter(|rule| !rule.is_custom)
            .cloned()
            .collect();
        self.custom_rules = rules
            .iter()
            .filter(|rule| rule.is_custom)
            .cloned()
            .collect();
        self.preferences.rule_type_order = build_ccleaner_rule_type_order(&rules);
        true
    }

    fn remove_custom_rule_order_entry(&mut self, custom_index: usize) {
        let mut seen = 0;
        if let Some(order_index) = self
            .preferences
            .rule_type_order
            .iter()
            .enumerate()
            .find_map(|(index, is_custom)| {
                if *is_custom {
                    let matches = seen == custom_index;
                    seen += 1;
                    matches.then_some(index)
                } else {
                    None
                }
            })
        {
            self.preferences.rule_type_order.remove(order_index);
        }
    }

    pub(super) fn can_execute(&self) -> bool {
        !self.load_failed && !self.dirty
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
        auto_save_enabled: bool,
        operations_busy: bool,
        estimated_sizes: &HashMap<String, u64>,
    ) -> bool {
        let mut changed = false;
        let mut save_requested = false;
        let mut import_requested = false;
        let mut export_requested = false;
        let mut reset_requested = false;
        let mut reset_completed = false;
        let mut path_action = None;
        let mut range_anchor = self.enabled_range_anchor.clone();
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
            if self.dirty {
                if self.error.is_none() {
                    ui.small(text(language, "rule_manager_changes_pending"));
                }
                let save_label = if self.error.is_some() {
                    "rule_manager_save_retry"
                } else {
                    "rule_manager_save"
                };
                if ui.button(text(language, save_label)).clicked() {
                    save_requested = true;
                }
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
                ui.label(text(language, "rule_manager_sort_label"));
                let previous_sort = self.display_sort;
                egui::ComboBox::from_id_salt("ccleaner_rule_manager_display_sort")
                    .selected_text(text(
                        language,
                        match self.display_sort {
                            RuleManagerDisplaySort::Manual => "rule_manager_sort_default",
                            RuleManagerDisplaySort::Name => "rule_manager_sort_name",
                            RuleManagerDisplaySort::Path => "rule_manager_sort_path",
                            RuleManagerDisplaySort::Size => "rule_manager_sort_size",
                        },
                    ))
                    .show_ui(ui, |ui| {
                        for (sort, key) in [
                            (RuleManagerDisplaySort::Manual, "rule_manager_sort_default"),
                            (RuleManagerDisplaySort::Name, "rule_manager_sort_name"),
                            (RuleManagerDisplaySort::Path, "rule_manager_sort_path"),
                            (RuleManagerDisplaySort::Size, "rule_manager_sort_size"),
                        ] {
                            ui.selectable_value(&mut self.display_sort, sort, text(language, key));
                        }
                    });
                if self.display_sort != previous_sort
                    && self.display_sort == RuleManagerDisplaySort::Size
                {
                    self.size_sort_ascending = false;
                }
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
                if ui
                    .button(text(language, "rule_manager_restore_defaults"))
                    .clicked()
                {
                    reset_requested = true;
                }
            });

            let query = self.query.clone();
            let visible_rule_indices = self
                .ordered_rule_indices()
                .into_iter()
                .enumerate()
                .filter_map(|(order_index, (is_custom, index))| {
                    let rule = if is_custom {
                        &self.custom_rules[index]
                    } else {
                        &self.builtin_rules[index]
                    };
                    let visible = (is_custom
                        || !deleted_builtin_rule_identities
                            .contains(&ccleaner_rule_identity(rule)))
                        && matches_query(rule, &query);
                    visible.then_some((order_index, is_custom, index))
                })
                .collect::<Vec<_>>();
            let allow_reorder = self.display_sort == RuleManagerDisplaySort::Manual;
            let mut visible_rule_indices = visible_rule_indices;
            match self.display_sort {
                RuleManagerDisplaySort::Manual => {}
                RuleManagerDisplaySort::Name => visible_rule_indices.sort_by(|left, right| {
                    self.rule_at(left.1, left.2)
                        .name
                        .to_lowercase()
                        .cmp(&self.rule_at(right.1, right.2).name.to_lowercase())
                }),
                RuleManagerDisplaySort::Path => visible_rule_indices.sort_by(|left, right| {
                    display_rule_path(self.rule_at(left.1, left.2))
                        .to_lowercase()
                        .cmp(&display_rule_path(self.rule_at(right.1, right.2)).to_lowercase())
                }),
                RuleManagerDisplaySort::Size if self.size_sort_ascending => {
                    visible_rule_indices.sort_by_cached_key(|(_, is_custom, index)| {
                        let identity = ccleaner_rule_identity(self.rule_at(*is_custom, *index));
                        estimated_sizes.get(&identity).copied().unwrap_or(0)
                    });
                }
                RuleManagerDisplaySort::Size => {
                    visible_rule_indices.sort_by_cached_key(|(_, is_custom, index)| {
                        let identity = ccleaner_rule_identity(self.rule_at(*is_custom, *index));
                        std::cmp::Reverse(estimated_sizes.get(&identity).copied().unwrap_or(0))
                    });
                }
            }

            ui.separator();
            let shift_pressed = ui.input(|input| input.modifiers.shift);
            let size_header_text = if self.display_sort == RuleManagerDisplaySort::Size {
                format!(
                    "{} {}",
                    text(language, "rule_manager_size"),
                    if self.size_sort_ascending {
                        "↑"
                    } else {
                        "↓"
                    }
                )
            } else {
                text(language, "rule_manager_size").to_owned()
            };
            let mut size_header_clicked = false;
            egui_extras::TableBuilder::new(ui)
                .id_salt("ccleaner_rule_manager_rows")
                .striped(true)
                .resizable(true)
                .max_scroll_height(420.0)
                .column(egui_extras::Column::initial(64.0).at_least(52.0))
                .column(egui_extras::Column::initial(110.0).at_least(90.0))
                .column(egui_extras::Column::initial(170.0).at_least(120.0))
                .column(egui_extras::Column::initial(84.0).at_least(72.0))
                .column(egui_extras::Column::initial(65.0).at_least(55.0))
                .column(egui_extras::Column::initial(130.0).at_least(90.0))
                .column(egui_extras::Column::initial(200.0).at_least(180.0))
                .header(28.0, |mut header| {
                    header.col(|ui| {
                        ui.strong(text(language, "rule_manager_enabled"));
                    });
                    header.col(|ui| {
                        ui.strong(text(language, "rule_manager_name"));
                    });
                    header.col(|ui| {
                        ui.strong(text(language, "rule_manager_path"));
                    });
                    header.col(|ui| {
                        if ui.button(&size_header_text).clicked() {
                            size_header_clicked = true;
                        }
                    });
                    header.col(|ui| {
                        ui.strong(text(language, "rule_manager_type"));
                    });
                    header.col(|ui| {
                        ui.strong(text(language, "rule_manager_note"));
                    });
                    header.col(|ui| {
                        ui.strong(text(language, "rule_manager_actions"));
                    });
                })
                .body(|mut body| {
                    let mut move_request = None;
                    let mut drag_request = None;
                    let mut delete_request = None;
                    let mut edit_request = None;
                    let mut range_request = None;
                    let protect_builtin_rules = self.preferences.protect_builtin_rules;
                    let anchor_visible_index = if shift_pressed {
                        range_anchor.as_ref().and_then(|anchor| {
                            visible_rule_indices
                                .iter()
                                .position(|(_, is_custom, index)| {
                                    let rule = if *is_custom {
                                        &self.custom_rules[*index]
                                    } else {
                                        &self.builtin_rules[*index]
                                    };
                                    ccleaner_rule_identity(rule) == *anchor
                                })
                        })
                    } else {
                        None
                    };
                    let anchor_enabled = anchor_visible_index.and_then(|anchor_index| {
                        let (_, is_custom, index) = visible_rule_indices[anchor_index];
                        let rule = if is_custom {
                            &self.custom_rules[index]
                        } else {
                            &self.builtin_rules[index]
                        };
                        Some(rule.enabled)
                    });
                    for (visible_index, (order_index, is_custom, index)) in
                        visible_rule_indices.iter().copied().enumerate()
                    {
                        let row_identity = {
                            let rule = if is_custom {
                                &self.custom_rules[index]
                            } else {
                                &self.builtin_rules[index]
                            };
                            ccleaner_rule_identity(rule)
                        };
                        body.row(30.0, |mut row| {
                            row.col(|ui| {
                                let rule = if is_custom {
                                    &mut self.custom_rules[index]
                                } else {
                                    &mut self.builtin_rules[index]
                                };
                                let drag_active =
                                    egui::DragAndDrop::has_payload_of_type::<String>(ui.ctx());
                                let enabled_before_click = rule.enabled;
                                let enabled = ui.checkbox(&mut rule.enabled, "");
                                if enabled.changed() {
                                    if drag_active {
                                        rule.enabled = enabled_before_click;
                                    } else {
                                        changed = true;
                                    }
                                }
                                if enabled.clicked() && !drag_active {
                                    let identity = ccleaner_rule_identity(rule);
                                    if shift_pressed {
                                        if let (Some(anchor_index), Some(anchor_enabled)) =
                                            (anchor_visible_index, anchor_enabled)
                                        {
                                            range_request =
                                                Some((anchor_index, visible_index, anchor_enabled));
                                        } else {
                                            range_anchor = Some(identity);
                                        }
                                    } else {
                                        range_anchor = Some(identity);
                                    }
                                }
                                if allow_reorder {
                                    record_rule_drop(ui, order_index, &mut drag_request);
                                }
                            });
                            row.col(|ui| {
                                let rule = if is_custom {
                                    &self.custom_rules[index]
                                } else {
                                    &self.builtin_rules[index]
                                };
                                if allow_reorder {
                                    ui.dnd_drag_source(
                                        ui.id().with("ccleaner_rule_drag_source"),
                                        row_identity.clone(),
                                        |ui| {
                                            ui.add_sized(
                                                ui.available_size(),
                                                egui::Label::new(&rule.name).truncate(),
                                            )
                                            .on_hover_text(&rule.name);
                                        },
                                    );
                                    record_rule_drop(ui, order_index, &mut drag_request);
                                } else {
                                    ui.add_sized(
                                        ui.available_size(),
                                        egui::Label::new(&rule.name).truncate(),
                                    )
                                    .on_hover_text(&rule.name);
                                }
                            });
                            row.col(|ui| {
                                let rule = if is_custom {
                                    &self.custom_rules[index]
                                } else {
                                    &self.builtin_rules[index]
                                };
                                if allow_reorder {
                                    ui.dnd_drag_source(
                                        ui.id().with("ccleaner_rule_drag_source"),
                                        row_identity.clone(),
                                        |ui| {
                                            let response = ui
                                                .add_sized(
                                                    ui.available_size(),
                                                    egui::Label::new(&rule.path).truncate(),
                                                )
                                                .on_hover_text(&rule.path);
                                            show_rule_path_context_menu(
                                                response,
                                                rule,
                                                language,
                                                &mut path_action,
                                            );
                                        },
                                    );
                                    record_rule_drop(ui, order_index, &mut drag_request);
                                } else {
                                    let response = ui
                                        .add_sized(
                                            ui.available_size(),
                                            egui::Label::new(&rule.path).truncate(),
                                        )
                                        .on_hover_text(&rule.path);
                                    show_rule_path_context_menu(
                                        response,
                                        rule,
                                        language,
                                        &mut path_action,
                                    );
                                }
                            });
                            row.col(|ui| {
                                let rule = if is_custom {
                                    &self.custom_rules[index]
                                } else {
                                    &self.builtin_rules[index]
                                };
                                let identity = ccleaner_rule_identity(rule);
                                if let Some(size) = estimated_sizes.get(&identity).copied() {
                                    if size > 0 {
                                        ui.label(format_rule_size(size));
                                    }
                                }
                            });
                            row.col(|ui| {
                                let rule = if is_custom {
                                    &self.custom_rules[index]
                                } else {
                                    &self.builtin_rules[index]
                                };
                                let label = kind_label(language, rule.kind);
                                if allow_reorder {
                                    ui.dnd_drag_source(
                                        ui.id().with("ccleaner_rule_drag_source"),
                                        row_identity.clone(),
                                        |ui| {
                                            ui.add_sized(
                                                ui.available_size(),
                                                egui::Label::new(label).truncate(),
                                            );
                                        },
                                    );
                                    record_rule_drop(ui, order_index, &mut drag_request);
                                } else {
                                    ui.add_sized(
                                        ui.available_size(),
                                        egui::Label::new(label).truncate(),
                                    );
                                }
                            });
                            row.col(|ui| {
                                let rule = if is_custom {
                                    &self.custom_rules[index]
                                } else {
                                    &self.builtin_rules[index]
                                };
                                if allow_reorder {
                                    ui.dnd_drag_source(
                                        ui.id().with("ccleaner_rule_drag_source"),
                                        row_identity.clone(),
                                        |ui| {
                                            ui.add_sized(
                                                ui.available_size(),
                                                egui::Label::new(&rule.note).truncate(),
                                            )
                                            .on_hover_text(&rule.note);
                                        },
                                    );
                                    record_rule_drop(ui, order_index, &mut drag_request);
                                } else {
                                    ui.add_sized(
                                        ui.available_size(),
                                        egui::Label::new(&rule.note).truncate(),
                                    )
                                    .on_hover_text(&rule.note);
                                }
                            });
                            row.col(|ui| {
                                let rule = if is_custom {
                                    &self.custom_rules[index]
                                } else {
                                    &self.builtin_rules[index]
                                };
                                let drag_active =
                                    egui::DragAndDrop::has_payload_of_type::<String>(ui.ctx());
                                ui.horizontal(|ui| {
                                    if allow_reorder
                                        && ui.small_button("↑").clicked()
                                        && !drag_active
                                        && visible_index > 0
                                    {
                                        move_request = Some((
                                            order_index,
                                            visible_rule_indices[visible_index - 1].0,
                                        ));
                                    }
                                    if allow_reorder
                                        && ui.small_button("↓").clicked()
                                        && !drag_active
                                        && visible_index + 1 < visible_rule_indices.len()
                                    {
                                        move_request = Some((
                                            order_index,
                                            visible_rule_indices[visible_index + 1].0,
                                        ));
                                    }
                                    if is_custom {
                                        if ui
                                            .small_button(text(language, "rule_manager_edit"))
                                            .clicked()
                                            && !drag_active
                                        {
                                            edit_request = Some(rule.clone());
                                        }
                                        if ui
                                            .small_button(text(language, "rule_manager_delete"))
                                            .clicked()
                                            && !drag_active
                                        {
                                            delete_request = Some(rule.clone());
                                        }
                                    } else {
                                        if ui
                                            .add_enabled(
                                                !protect_builtin_rules && !drag_active,
                                                egui::Button::new(text(
                                                    language,
                                                    "rule_manager_delete",
                                                )),
                                            )
                                            .clicked()
                                        {
                                            delete_request = Some(rule.clone());
                                        }
                                        ui.weak(text(language, "rule_manager_builtin"));
                                    }
                                });
                                if allow_reorder {
                                    record_rule_drop(ui, order_index, &mut drag_request);
                                }
                            });
                        });
                    }
                    if let Some((start, end, enabled)) = range_request {
                        let first = start.min(end);
                        let last = start.max(end);
                        for (_, is_custom, index) in visible_rule_indices
                            .iter()
                            .copied()
                            .skip(first)
                            .take(last - first + 1)
                        {
                            let rule = if is_custom {
                                &mut self.custom_rules[index]
                            } else {
                                &mut self.builtin_rules[index]
                            };
                            rule.enabled = enabled;
                        }
                    }
                    if let Some((identity, destination_child)) = drag_request {
                        changed |= self.move_ordered_rule_to(&identity, destination_child);
                    } else if let Some((from, to)) = move_request {
                        self.swap_ordered_rules(from, to);
                        changed = true;
                    }
                    if let Some(rule) = delete_request {
                        self.pending_delete = Some(rule);
                    }
                    if let Some(rule) = edit_request {
                        self.begin_edit(rule);
                    }
                });
            if size_header_clicked {
                if self.display_sort == RuleManagerDisplaySort::Size {
                    self.size_sort_ascending = !self.size_sort_ascending;
                } else {
                    self.display_sort = RuleManagerDisplaySort::Size;
                    self.size_sort_ascending = false;
                }
            }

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
                                self.preferences.rule_type_order.push(true);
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
        if let Some((action, raw_path, path)) = path_action {
            self.path_action_notice = match action {
                crate::file_context_actions::FileContextAction::Copy => {
                    ui.ctx().copy_text(raw_path);
                    Some(Ok(()))
                }
                action => crate::file_context_actions::execute(action, &path)
                    .err()
                    .map(Err),
            };
        }
        if let Some(notice) = &self.path_action_notice {
            match notice {
                Ok(()) => {
                    ui.colored_label(
                        app_material::success(),
                        text(language, "cleanup_context_copy_succeeded"),
                    );
                }
                Err(error) => {
                    ui.colored_label(
                        app_material::error(),
                        text(language, "cleanup_context_action_failed").replace("{error}", error),
                    );
                }
            }
        }
        self.enabled_range_anchor = range_anchor;

        if self.show_delete_confirmation(ui.ctx(), language) {
            changed = true;
        }
        if reset_requested {
            self.pending_reset = true;
        }
        if self.show_reset_confirmation(ui.ctx(), language) {
            changed = true;
            reset_completed = true;
        }
        if import_requested && self.import_rules(language) {
            changed = true;
        }
        if export_requested {
            self.export_rules(language);
        }
        if changed {
            self.reconcile_rule_type_order();
            self.dirty = true;
            if auto_save_enabled {
                let _ = self.persist();
            } else if self.error.is_none() {
                self.notice = None;
            }
            if reset_completed && !self.dirty {
                self.notice = Some("rule_manager_defaults_restored".to_owned());
            }
        } else if save_requested {
            let _ = self.persist();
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
                    self.remove_custom_rule_order_entry(index);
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

    fn show_reset_confirmation(&mut self, context: &egui::Context, language: Language) -> bool {
        if !self.pending_reset {
            return false;
        }
        let mut confirmed = false;
        let mut cancelled = false;
        egui::Window::new(text(language, "rule_manager_restore_defaults_title"))
            .id(egui::Id::new("ccleaner_rule_manager_restore_defaults"))
            .collapsible(false)
            .resizable(false)
            .show(context, |ui| {
                ui.label(text(language, "rule_manager_restore_defaults_confirm"));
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
            self.pending_reset = false;
            return false;
        }
        if !confirmed {
            return false;
        }
        self.pending_reset = false;
        match self.provider.load_default_builtin_rules() {
            Ok(rules) => {
                self.builtin_rules = rules;
                self.custom_rules.clear();
                self.enabled_range_anchor = None;
                self.preferences = CcleanerRuleManagerPreferences::default();
                self.preferences.rule_type_order =
                    build_ccleaner_rule_type_order(&self.builtin_rules);
                self.clear_edit_form();
                self.pending_delete = None;
                self.import_result = None;
                self.error = None;
                true
            }
            Err(error) => {
                self.error = Some(format!(
                    "{} {error}",
                    text(language, "rule_manager_restore_defaults_failed")
                ));
                self.notice = None;
                false
            }
        }
    }

    fn persist(&mut self) -> Result<(), String> {
        match self.provider.save_rule_set(
            &self.builtin_rules,
            &self.custom_rules,
            &self.preferences,
        ) {
            Ok(()) => {
                self.error = None;
                self.notice = Some("rule_manager_saved".to_owned());
                self.dirty = false;
                Ok(())
            }
            Err(error) => {
                self.activity_tasks.record_sampled_session_error(
                    "Save Cleaner Plus rules",
                    "Rule configuration could not be persisted.",
                    3,
                );
                self.error = Some(error.clone());
                self.notice = None;
                self.dirty = true;
                Err(error)
            }
        }
    }

    pub(super) fn set_auto_save_enabled(&mut self, enabled: bool) -> Result<(), String> {
        if enabled && self.dirty {
            self.persist()
        } else {
            Ok(())
        }
    }

    pub(super) fn save_pending_changes(&mut self) -> Result<(), String> {
        if self.dirty {
            self.persist()
        } else {
            Ok(())
        }
    }

    pub(super) fn has_unsaved_changes(&self) -> bool {
        self.dirty
    }

    pub(super) fn replace_loaded_rule_set(
        &mut self,
        builtin_rules: Vec<CcleanerRule>,
        custom_rules: Vec<CcleanerRule>,
        mut preferences: CcleanerRuleManagerPreferences,
        load_error: Option<String>,
    ) {
        preferences.rule_type_order = normalize_ccleaner_rule_type_order(
            &preferences.rule_type_order,
            builtin_rules.len(),
            custom_rules.len(),
        );
        self.builtin_rules = builtin_rules;
        self.custom_rules = custom_rules;
        self.preferences = preferences;
        self.enabled_range_anchor = None;
        self.editing_rule = None;
        self.pending_delete = None;
        self.pending_reset = false;
        self.load_failed = load_error.is_some();
        self.error = load_error;
        self.notice = None;
        self.import_result = None;
        self.dirty = false;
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
            let mut all_rules = merge_ccleaner_rule_sets(
                &old_builtins,
                &old_custom,
                &self.preferences.rule_type_order,
            );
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
            let rule_type_order = build_ccleaner_rule_type_order(&all_rules);
            self.builtin_rules = all_rules
                .iter()
                .filter(|rule| !rule.is_custom)
                .cloned()
                .collect();
            self.custom_rules = all_rules
                .into_iter()
                .filter(|rule| rule.is_custom)
                .collect();
            let changed = old_builtins != self.builtin_rules
                || old_custom != self.custom_rules
                || self.preferences.rule_type_order != rule_type_order;
            self.preferences.rule_type_order = rule_type_order;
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
            let all_rules = merge_ccleaner_rule_sets(
                &self.builtin_rules,
                &self.custom_rules,
                &self.preferences.rule_type_order,
            );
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

fn record_rule_drop(ui: &mut egui::Ui, order_index: usize, request: &mut Option<(String, usize)>) {
    let response = ui.interact(
        ui.max_rect(),
        ui.id().with("ccleaner_rule_drop_target"),
        egui::Sense::hover(),
    );
    let Some(identity) = response.dnd_release_payload::<String>() else {
        return;
    };
    let pointer_y = response
        .interact_pointer_pos()
        .map_or(response.rect.center().y, |position| position.y);
    let after = pointer_y > response.rect.center().y;
    *request = Some((identity.as_ref().clone(), order_index + usize::from(after)));
}

fn matches_query(rule: &CcleanerRule, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || rule.name.to_lowercase().contains(&query)
        || rule.path.to_lowercase().contains(&query)
        || rule.note.to_lowercase().contains(&query)
}

fn display_rule_path(rule: &CcleanerRule) -> String {
    if rule.kind == CleanupRuleKind::Glob {
        format!("{} | {}", rule.path, rule.pattern)
    } else {
        rule.path.clone()
    }
}

fn format_rule_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut unit = 0usize;
    while size >= 1024.0 && unit + 1 < UNITS.len() {
        size /= 1024.0;
        unit += 1;
    }
    format!("{size:.2} {}", UNITS[unit])
}

fn show_rule_path_context_menu(
    response: egui::Response,
    rule: &CcleanerRule,
    language: Language,
    path_action: &mut Option<(
        crate::file_context_actions::FileContextAction,
        String,
        std::path::PathBuf,
    )>,
) {
    response.context_menu(|ui| {
        let path = std::path::PathBuf::from(
            app_core::path_expansion::expand_windows_environment_variables(&rule.path),
        );
        if ui
            .add_enabled(
                !rule.path.is_empty(),
                egui::Button::new(text(language, "cleanup_context_copy_path")),
            )
            .clicked()
        {
            *path_action = Some((
                crate::file_context_actions::FileContextAction::Copy,
                rule.path.clone(),
                path.clone(),
            ));
            ui.close();
        }
        ui.separator();
        if ui
            .add_enabled(
                path.is_file(),
                egui::Button::new(text(language, "cleanup_context_open_file")),
            )
            .clicked()
        {
            *path_action = Some((
                crate::file_context_actions::FileContextAction::Open,
                rule.path.clone(),
                path.clone(),
            ));
            ui.close();
        }
        if ui
            .add_enabled(
                path.exists(),
                egui::Button::new(text(language, "cleanup_context_reveal_path")),
            )
            .clicked()
        {
            *path_action = Some((
                crate::file_context_actions::FileContextAction::Reveal,
                rule.path.clone(),
                path,
            ));
            ui.close();
        }
    });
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
