use crate::gui_e2e::Target;
use crate::language::{self, Language};
use crate::Page;
use app_material::{palette, ThemeMode};
use eframe::egui::{self, Button, Color32, Key, Modifiers, RichText};

#[derive(Clone, Copy)]
struct Link {
    page: Page,
    label: &'static str,
    keywords: &'static str,
}

impl Link {
    const fn new(page: Page, label: &'static str, keywords: &'static str) -> Self {
        Self {
            page,
            label,
            keywords,
        }
    }

    fn matches(self, terms: &[String]) -> bool {
        let english = language::text(Language::English, self.label).to_lowercase();
        let simplified = language::text(Language::SimplifiedChinese, self.label);
        let traditional = language::text(Language::TraditionalChinese, self.label);
        terms.iter().all(|term| {
            english.contains(term)
                || simplified.contains(term)
                || traditional.contains(term)
                || self.keywords.contains(term)
        })
    }
}

const PREFERENCES: Link = Link::new(Page::Preferences, "nav_preferences", "settings 设置 設定");
const GROUPS: &[(&str, &[Link])] = &[
    (
        "workspace",
        &[
            Link::new(Page::Overview, "nav_overview", "summary 概况 總覽"),
            Link::new(Page::Activity, "nav_activity", "tasks history 任务 任務"),
            Link::new(Page::Agent, "nav_ai_agent", "pi chat 对话 對話 聊天"),
        ],
    ),
    (
        "macos_navigation_files",
        &[
            Link::new(
                Page::Applications,
                "nav_applications",
                "app uninstall 卸载 解除安裝",
            ),
            Link::new(
                Page::Packages,
                "nav_packages",
                "homebrew brew macports app store 软件更新 軟體更新",
            ),
            Link::new(Page::Downloads, "nav_downloads", "download 下载 下載"),
            Link::new(
                Page::Archives,
                "nav_archives",
                "zip unzip rar tar extract 解压 解壓",
            ),
            Link::new(Page::Screenshots, "nav_screenshots", "capture 截屏 擷取"),
        ],
    ),
    (
        "macos_navigation_system",
        &[
            Link::new(
                Page::Monitoring,
                "nav_monitoring",
                "cpu ram memory battery 内存 記憶體 電池",
            ),
            Link::new(Page::Cleanup, "nav_cleanup", "mole cache storage 缓存 快取"),
            Link::new(
                Page::Security,
                "nav_security",
                "firewall antivirus machunt clamav yara 防火墙 防火牆 病毒",
            ),
            Link::new(Page::Startup, "nav_startup", "login 登录项 登入項目"),
            Link::new(Page::Automation, "nav_automation", "schedule 计划 排程"),
            Link::new(Page::Hosts, "nav_hosts", "dns 域名 網域"),
            Link::new(
                Page::KuduPerformanceDiagnostics,
                "kudu_diag_nav",
                "kudu benchmark 性能 效能",
            ),
            Link::new(Page::PosixKuduSettings, "kudu_settings_nav", "kudu config"),
        ],
    ),
    (
        "macos_navigation_devices",
        &[
            Link::new(Page::AndroidDevices, "nav_android_devices", "adb 安卓 裝置"),
            Link::new(Page::AndroidHelp, "nav_android_help", "adb guide 教程 指南"),
        ],
    ),
    (
        "macos_navigation_app",
        &[Link::new(Page::About, "nav_about", "version 更新 版本")],
    ),
];

#[derive(Clone, Copy, PartialEq)]
enum SearchCommand {
    Previous,
    Next,
    Open,
    Clear,
}

#[derive(Default)]
pub(super) struct MacosNavigation {
    query: String,
    selection: usize,
    composing: bool,
    reveal_page: Option<Page>,
}

impl MacosNavigation {
    pub(super) fn reveal(&mut self, page: Page) {
        self.query.clear();
        self.selection = 0;
        self.composing = false;
        self.reveal_page = Some(page);
    }

    pub(super) fn show(
        &mut self,
        context: &egui::Context,
        page: Page,
        theme: ThemeMode,
        language: Language,
        warning: Option<&str>,
    ) -> Option<Page> {
        let allow_shortcuts = context.memory(|memory| memory.top_modal_layer().is_none());
        let (settings_shortcut, search_shortcut) = if allow_shortcuts {
            context.input_mut(|input| {
                (
                    input.consume_key(Modifiers::MAC_CMD, Key::Comma),
                    input.consume_key(Modifiers::MAC_CMD, Key::K),
                )
            })
        } else {
            (false, false)
        };

        let colors = palette(theme);
        egui::SidePanel::left("navigation")
            .exact_width(205.0)
            .frame(
                egui::Frame::new()
                    .fill(colors.surface_container)
                    .inner_margin(egui::Margin::same(14)),
            )
            .show(context, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                let text = |key| language::text(language, key);
                let search_id = ui.make_persistent_id("macos_feature_search");
                let settings_clicked = egui::TopBottomPanel::bottom("macos_navigation_settings")
                    .frame(egui::Frame::NONE)
                    .show_inside(ui, |ui| {
                        ui.add_space(4.0);
                        let button = navigation_button(
                            ui,
                            text(PREFERENCES.label),
                            page == Page::Preferences,
                        )
                        .shortcut_text("⌘,");
                        ui.add(button).clicked()
                    })
                    .inner;
                let opening_settings = settings_clicked || settings_shortcut;
                if opening_settings {
                    self.reveal(Page::Preferences);
                    ui.memory_mut(|memory| memory.surrender_focus(search_id));
                }

                if search_shortcut && !opening_settings {
                    ui.memory_mut(|memory| memory.request_focus(search_id));
                }
                let focus = ui.memory(|memory| memory.has_focus(search_id));
                let command = if focus && allow_shortcuts {
                    self.search_command(ui)
                } else {
                    self.composing = false;
                    None
                };
                if command == Some(SearchCommand::Clear) {
                    self.query.clear();
                    self.selection = 0;
                    ui.memory_mut(|memory| memory.surrender_focus(search_id));
                }

                let search = ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .id(search_id)
                        .hint_text(text("macos_navigation_search"))
                        .desired_width(f32::INFINITY)
                        .min_size(egui::vec2(0.0, ui.spacing().interact_size.y))
                        .vertical_align(egui::Align::Center)
                        .margin(egui::Margin::symmetric(8, 4))
                        .char_limit(120)
                        .return_key(None),
                );
                if search.changed() {
                    self.selection = 0;
                }
                if let Some(error) = warning {
                    ui.label(
                        RichText::new(text("preferences_unavailable"))
                            .small()
                            .color(app_material::warning()),
                    )
                    .on_hover_text(error);
                }
                ui.add_space(5.0);

                let requested_page = if self.query.trim().is_empty() {
                    self.show_groups(ui, page, language, colors.text_secondary)
                } else {
                    self.show_search_results(ui, language, focus, command)
                };
                if let Some(requested_page) = requested_page {
                    self.reveal(requested_page);
                    ui.memory_mut(|memory| memory.surrender_focus(search_id));
                }
                if opening_settings {
                    Some(Page::Preferences)
                } else {
                    requested_page
                }
            })
            .inner
    }

    fn search_command(&mut self, ui: &egui::Ui) -> Option<SearchCommand> {
        ui.input_mut(|input| {
            let mut ime_event = false;
            for event in &input.events {
                match event {
                    egui::Event::Ime(egui::ImeEvent::Preedit(value)) => {
                        self.composing = !value.is_empty();
                        ime_event = true;
                    }
                    egui::Event::Ime(egui::ImeEvent::Commit(_) | egui::ImeEvent::Disabled) => {
                        self.composing = false;
                        ime_event = true;
                    }
                    _ => {}
                }
            }
            if self.composing || ime_event {
                return None;
            }
            [
                (Key::Escape, SearchCommand::Clear),
                (Key::ArrowUp, SearchCommand::Previous),
                (Key::ArrowDown, SearchCommand::Next),
                (Key::Enter, SearchCommand::Open),
            ]
            .into_iter()
            .find_map(|(key, command)| input.consume_key(Modifiers::NONE, key).then_some(command))
        })
    }

    fn show_groups(
        &mut self,
        ui: &mut egui::Ui,
        page: Page,
        language: Language,
        secondary: Color32,
    ) -> Option<Page> {
        let reveal_page = self.reveal_page.take();
        egui::ScrollArea::vertical()
            .id_salt("macos_navigation_groups")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut requested_page = None;
                for &(heading, links) in GROUPS {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(language::text(language, heading))
                            .small()
                            .strong()
                            .color(secondary),
                    );
                    for link in links {
                        let response = navigation_row(
                            ui,
                            language::text(language, link.label),
                            page == link.page,
                        )
                        .e2e_navigation(link.page);
                        if reveal_page == Some(link.page) {
                            response.scroll_to_me(None);
                        }
                        if response.clicked() {
                            requested_page = Some(link.page);
                        }
                    }
                }
                requested_page
            })
            .inner
    }

    fn show_search_results(
        &mut self,
        ui: &mut egui::Ui,
        language: Language,
        focused: bool,
        command: Option<SearchCommand>,
    ) -> Option<Page> {
        let terms: Vec<_> = self
            .query
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        let matches: Vec<_> = GROUPS
            .iter()
            .flat_map(|(_, links)| links.iter().copied())
            .chain([PREFERENCES])
            .filter(|link| link.matches(&terms))
            .collect();
        if matches.is_empty() {
            ui.label(language::text(language, "macos_navigation_no_results"));
            if ui
                .button(language::text(language, "macos_navigation_clear"))
                .clicked()
            {
                self.query.clear();
                self.selection = 0;
            }
            return None;
        }

        self.selection = self.selection.min(matches.len() - 1);
        match command {
            Some(SearchCommand::Previous) => self.selection = self.selection.saturating_sub(1),
            Some(SearchCommand::Next) => {
                self.selection = (self.selection + 1).min(matches.len() - 1)
            }
            Some(SearchCommand::Open) => return Some(matches[self.selection].page),
            _ => {}
        }

        egui::ScrollArea::vertical()
            .id_salt("macos_navigation_search_results")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut requested_page = None;
                for (index, link) in matches.into_iter().enumerate() {
                    let active = focused && index == self.selection;
                    let response = navigation_row(ui, language::text(language, link.label), active);
                    if active
                        && matches!(command, Some(SearchCommand::Previous | SearchCommand::Next))
                    {
                        response.scroll_to_me(None);
                    }
                    if response.clicked() {
                        requested_page = Some(link.page);
                    }
                }
                requested_page
            })
            .inner
    }
}

fn navigation_row(ui: &mut egui::Ui, label: &str, selected: bool) -> egui::Response {
    ui.add(navigation_button(ui, label, selected))
        .on_hover_text(label)
}

fn navigation_button(ui: &egui::Ui, label: &str, selected: bool) -> Button<'static> {
    let text = if selected {
        RichText::new(label).strong()
    } else {
        RichText::new(label)
    };
    Button::selectable(selected, text)
        .min_size(egui::vec2(
            ui.available_width(),
            ui.spacing().interact_size.y,
        ))
        .truncate()
}

#[test]
fn macos_navigation_links_every_available_page_once() {
    let mut links = GROUPS.iter().flat_map(|(_, items)| items.iter().map(|item| item.page)).collect::<Vec<_>>();
    links.push(PREFERENCES.page);
    assert_eq!(links.len(), Page::ALL.len());
    for page in Page::ALL {
        assert_eq!(links.iter().filter(|&item| item == page).count(), 1, "{page:?}");
    }
}
