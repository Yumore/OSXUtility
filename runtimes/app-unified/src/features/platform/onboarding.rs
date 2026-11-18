use crate::language::{self, Language};
use crate::{material_card, palette};
use app_material::ThemeMode;
use eframe::egui;

#[derive(Clone, Copy, Debug)]
pub(crate) struct OnboardingOptions {
    pub(crate) language: Language,
    pub(crate) run_at_startup: bool,
    pub(crate) tray_enabled: bool,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) scheduled_clean: bool,
}

pub(crate) struct Onboarding {
    step: usize,
    selected_language: Option<Language>,
    run_at_startup: bool,
    tray_enabled: bool,
    scheduled_clean: bool,
}

impl Default for Onboarding {
    fn default() -> Self {
        Self {
            step: 0,
            selected_language: None,
            run_at_startup: true,
            tray_enabled: true,
            scheduled_clean: true,
        }
    }
}

impl Onboarding {
    pub(crate) fn show(
        &mut self,
        context: &egui::Context,
        language: Language,
        theme: ThemeMode,
        scheduled_clean_supported: bool,
    ) -> Option<OnboardingOptions> {
        let language = language.effective();
        let screen = context.content_rect();
        egui::Area::new(egui::Id::new("first-run-onboarding-backdrop"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(context, |ui| {
                let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter()
                    .rect_filled(rect, 0.0, egui::Color32::from_black_alpha(168));
            });

        let colors = palette(theme);
        let mut finish = false;
        egui::Window::new("first-run-onboarding")
            .id(egui::Id::new("first-run-onboarding"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .movable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .fixed_size(egui::vec2(520.0, 430.0))
            .frame(
                egui::Frame::window(&context.style())
                    .fill(colors.surface_container)
                    .corner_radius(egui::CornerRadius::same(24))
                    .inner_margin(egui::Margin::same(24)),
            )
            .show(context, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(language::text(language, "onboarding_brand"))
                            .size(13.0)
                            .color(colors.primary),
                    );
                    ui.add_space(12.0);
                });

                match self.step {
                    0 => self.show_language_step(ui, language),
                    1 => self.show_welcome_step(ui, language, theme),
                    2 => self.show_settings_step(ui, language, scheduled_clean_supported),
                    _ => self.show_finish_step(ui, language, scheduled_clean_supported),
                }

                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    for index in 0..4 {
                        let active = index == self.step;
                        let color = if active {
                            colors.primary
                        } else {
                            colors.outline_variant
                        };
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                        ui.painter().circle_filled(
                            rect.center(),
                            if active { 4.0 } else { 3.0 },
                            color,
                        );
                    }
                });
                ui.add_space(20.0);
                ui.horizontal(|ui| {
                    if self.step > 0
                        && ui
                            .button(language::text(language, "onboarding_back"))
                            .clicked()
                    {
                        self.step -= 1;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = if self.step >= 3 {
                            language::text(language, "onboarding_finish")
                        } else {
                            language::text(language, "onboarding_continue")
                        };
                        if ui.button(label).clicked() {
                            if self.step >= 3 {
                                finish = true;
                            } else {
                                self.step += 1;
                            }
                        }
                    });
                });
            });

        if finish {
            Some(OnboardingOptions {
                language: self.selected_language.unwrap_or(language),
                run_at_startup: self.run_at_startup,
                tray_enabled: self.tray_enabled,
                scheduled_clean: scheduled_clean_supported && self.scheduled_clean,
            })
        } else {
            None
        }
    }

    fn show_language_step(&mut self, ui: &mut egui::Ui, language: Language) {
        ui.vertical_centered(|ui| {
            ui.heading(language::text(language, "onboarding_language_title"));
            ui.label(language::text(language, "onboarding_language_description"));
            ui.add_space(24.0);
            for (choice, key) in [
                (
                    Language::SimplifiedChinese,
                    "onboarding_language_simplified",
                ),
                (
                    Language::TraditionalChinese,
                    "onboarding_language_traditional",
                ),
                (Language::English, "onboarding_language_english"),
            ] {
                let selected = self.selected_language.unwrap_or(language) == choice;
                if ui
                    .selectable_label(selected, language::text(language, key))
                    .clicked()
                {
                    // The caller reads this value from the preferences once the choice has been
                    // returned; the language page itself does not mutate persisted state.
                    self.selected_language = Some(choice);
                }
            }
        });
    }

    fn show_welcome_step(&self, ui: &mut egui::Ui, language: Language, theme: ThemeMode) {
        ui.vertical_centered(|ui| {
            ui.add_space(16.0);
            ui.heading(language::text(language, "onboarding_welcome_title"));
            ui.add_space(12.0);
            ui.label(language::text(language, "onboarding_welcome_description"));
            ui.add_space(24.0);
            material_card(ui, theme, |ui| {
                ui.label(language::text(language, "onboarding_feature_cleanup"));
                ui.label(language::text(language, "onboarding_feature_security"));
                ui.label(language::text(language, "onboarding_feature_tools"));
            });
        });
    }

    fn show_settings_step(
        &mut self,
        ui: &mut egui::Ui,
        language: Language,
        scheduled_clean_supported: bool,
    ) {
        ui.heading(language::text(language, "onboarding_setup_title"));
        ui.label(language::text(language, "onboarding_setup_description"));
        ui.add_space(20.0);
        ui.checkbox(
            &mut self.run_at_startup,
            language::text(language, "onboarding_run_at_startup"),
        );
        ui.small(language::text(language, "onboarding_startup_description"));
        ui.checkbox(
            &mut self.tray_enabled,
            language::text(language, "onboarding_tray_enabled"),
        );
        if scheduled_clean_supported {
            ui.checkbox(
                &mut self.scheduled_clean,
                language::text(language, "onboarding_scheduled_clean"),
            );
            ui.small(language::text(
                language,
                "onboarding_scheduled_clean_description",
            ));
        }
    }

    fn show_finish_step(
        &self,
        ui: &mut egui::Ui,
        language: Language,
        scheduled_clean_supported: bool,
    ) {
        ui.vertical_centered(|ui| {
            ui.add_space(18.0);
            ui.heading(language::text(language, "onboarding_finish_title"));
            ui.add_space(12.0);
            ui.label(language::text(language, "onboarding_finish_description"));
            if scheduled_clean_supported && self.scheduled_clean {
                ui.add_space(12.0);
                ui.label(language::text(language, "onboarding_finish_schedule"));
            }
        });
    }

    pub(crate) fn selected_language(&self) -> Option<Language> {
        self.selected_language
    }
}
