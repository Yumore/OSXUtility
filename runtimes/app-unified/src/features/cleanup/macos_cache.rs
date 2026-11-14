use crate::language::Language;
use app_material::ThemeMode;
use eframe::egui;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant, SystemTime};

#[path = "macos_cache/mole_summary.rs"]
mod mole_summary;
#[path = "macos_cache/trash_notice.rs"]
mod trash_notice;

use mole_summary::MoleSummary;
use trash_notice::TrashNotice;

const MAX_SCAN_ENTRIES: usize = 200_000;
const MAX_CANDIDATES: usize = 20_000;
const MAX_SCAN_TIME: Duration = Duration::from_secs(30);
const MAX_VISIBLE_CANDIDATES: usize = 1_000;
const MOLE_RULE: Rule = Rule {
    id: "mole-preview",
    name: "Mole dry-run preview",
    pattern: "",
    category: "Mole Preview",
    safety: 2,
    module: "Mole",
    caution: Some("Mole identified this path. Review it carefully before cleanup."),
};

#[derive(Clone, Copy)]
struct Rule {
    id: &'static str,
    name: &'static str,
    pattern: &'static str,
    category: &'static str,
    safety: u8,
    module: &'static str,
    caution: Option<&'static str>,
}

const RULES: &[Rule] = &[
    Rule {
        id: "user-caches",
        name: "User application caches",
        pattern: "~/Library/Caches/*",
        category: "Application Cache",
        safety: 1,
        module: "Adieu",
        caution: Some("Quit the related app first. Cache files may be in use."),
    },
    Rule {
        id: "user-logs",
        name: "Application logs",
        pattern: "~/Library/Logs/*",
        category: "Logs",
        safety: 1,
        module: "Adieu",
        caution: Some("Logs can help diagnose app problems."),
    },
    Rule {
        id: "xcode-derived",
        name: "Xcode DerivedData",
        pattern: "~/Library/Developer/Xcode/DerivedData/*",
        category: "Developer Cache",
        safety: 0,
        module: "Adieu",
        caution: None,
    },
    Rule {
        id: "simulator-cache",
        name: "Xcode Simulator caches",
        pattern: "~/Library/Developer/CoreSimulator/Caches/*",
        category: "Developer Cache",
        safety: 0,
        module: "Adieu",
        caution: Some("Quit Xcode and Simulator before cleanup."),
    },
    Rule {
        id: "xcode-archives",
        name: "Xcode Archives",
        pattern: "~/Library/Developer/Xcode/Archives/*",
        category: "Developer Cache",
        safety: 1,
        module: "Adieu",
        caution: Some("Archives may contain release builds and debug symbols."),
    },
    Rule {
        id: "homebrew-downloads",
        name: "Homebrew download cache",
        pattern: "~/Library/Caches/Homebrew/downloads/*",
        category: "Package Cache",
        safety: 0,
        module: "Adieu",
        caution: None,
    },
    Rule {
        id: "chrome-cache",
        name: "Chrome cache",
        pattern: "~/Library/Caches/Google/Chrome/*",
        category: "Browser Cache",
        safety: 0,
        module: "MacAegis",
        caution: None,
    },
    Rule {
        id: "chrome-profile-cache",
        name: "Chrome profile cache",
        pattern: "~/Library/Application Support/Google/Chrome/Default/Cache/*",
        category: "Browser Cache",
        safety: 1,
        module: "MacAegis",
        caution: Some("Close Chrome first. Profile data is kept outside this cache folder."),
    },
    Rule {
        id: "safari-cache",
        name: "Safari cache",
        pattern: "~/Library/Caches/com.apple.Safari/*",
        category: "Browser Cache",
        safety: 0,
        module: "MacAegis",
        caution: None,
    },
    Rule {
        id: "firefox-cache",
        name: "Firefox HTTP cache",
        pattern: "~/Library/Caches/Firefox/Profiles/*/cache2/*",
        category: "Browser Cache",
        safety: 0,
        module: "MacAegis",
        caution: None,
    },
    Rule {
        id: "edge-cache",
        name: "Edge cache",
        pattern: "~/Library/Caches/Microsoft Edge/*",
        category: "Browser Cache",
        safety: 0,
        module: "MacAegis",
        caution: None,
    },
    Rule {
        id: "brave-cache",
        name: "Brave cache",
        pattern: "~/Library/Caches/BraveSoftware/*",
        category: "Browser Cache",
        safety: 0,
        module: "MacAegis",
        caution: None,
    },
    Rule {
        id: "arc-cache",
        name: "Arc cache",
        pattern: "~/Library/Caches/company.thebrowser.Browser/*",
        category: "Browser Cache",
        safety: 0,
        module: "MacAegis",
        caution: None,
    },
    Rule {
        id: "swiftpm-cache",
        name: "Swift Package Manager cache",
        pattern: "~/Library/Caches/org.swift.swiftpm/*",
        category: "Developer Cache",
        safety: 0,
        module: "AIMacCleaner",
        caution: None,
    },
    Rule {
        id: "cocoapods-cache",
        name: "CocoaPods cache",
        pattern: "~/Library/Caches/CocoaPods/*",
        category: "Package Cache",
        safety: 0,
        module: "AIMacCleaner",
        caution: None,
    },
    Rule {
        id: "npm-cache",
        name: "npm package cache",
        pattern: "~/.npm/_cacache/*",
        category: "Package Cache",
        safety: 0,
        module: "AIMacCleaner",
        caution: None,
    },
    Rule {
        id: "yarn-cache",
        name: "Yarn cache",
        pattern: "~/Library/Caches/Yarn/*",
        category: "Package Cache",
        safety: 0,
        module: "AIMacCleaner",
        caution: None,
    },
    Rule {
        id: "pnpm-cache",
        name: "pnpm package store",
        pattern: "~/Library/pnpm/store/*",
        category: "Package Cache",
        safety: 1,
        module: "AIMacCleaner",
        caution: Some("Packages will be downloaded again when needed."),
    },
    Rule {
        id: "gradle-cache",
        name: "Gradle dependency cache",
        pattern: "~/.gradle/caches/*",
        category: "Package Cache",
        safety: 1,
        module: "AIMacCleaner",
        caution: Some("Dependencies will be downloaded again when needed."),
    },
    Rule {
        id: "maven-cache",
        name: "Maven dependency cache",
        pattern: "~/.m2/repository/*",
        category: "Package Cache",
        safety: 1,
        module: "AIMacCleaner",
        caution: Some("Dependencies will be downloaded again when needed."),
    },
    Rule {
        id: "pip-cache",
        name: "pip download cache",
        pattern: "~/.cache/pip/*",
        category: "Package Cache",
        safety: 0,
        module: "AIMacCleaner",
        caution: None,
    },
    Rule {
        id: "uv-cache",
        name: "uv download cache",
        pattern: "~/.cache/uv/*",
        category: "Package Cache",
        safety: 0,
        module: "AIMacCleaner",
        caution: None,
    },
    Rule {
        id: "cargo-registry-cache",
        name: "Cargo registry download cache",
        pattern: "~/.cargo/registry/cache/*",
        category: "Package Cache",
        safety: 0,
        module: "AIMacCleaner",
        caution: None,
    },
    Rule {
        id: "jetbrains-cache",
        name: "JetBrains application caches",
        pattern: "~/Library/Caches/JetBrains/*",
        category: "Application Cache",
        safety: 1,
        module: "AIMacCleaner",
        caution: Some("Close JetBrains applications first."),
    },
    Rule {
        id: "vscode-cache",
        name: "Visual Studio Code cache",
        pattern: "~/Library/Caches/com.microsoft.VSCode/*",
        category: "Application Cache",
        safety: 0,
        module: "AIMacCleaner",
        caution: None,
    },
    Rule {
        id: "docker-logs",
        name: "Docker Desktop logs",
        pattern: "~/Library/Containers/com.docker.docker/Data/log/*",
        category: "Logs",
        safety: 1,
        module: "AIMacCleaner",
        caution: Some("Logs can help diagnose Docker problems."),
    },
];

#[derive(Clone)]
pub(super) struct Candidate {
    pub(super) path: PathBuf,
    pub(super) name: String,
    pub(super) folder: PathBuf,
    pub(super) size_bytes: u64,
    pub(super) modified: SystemTime,
    pub(super) file_type: String,
    pub(super) categories: Vec<&'static str>,
    pub(super) rules: Vec<&'static str>,
    pub(super) modules: Vec<&'static str>,
    pub(super) safety: u8,
    pub(super) cautions: Vec<&'static str>,
}

#[derive(Default)]
pub(super) struct ScanReport {
    pub(super) candidates: Vec<Candidate>,
    pub(super) total_candidates: usize,
    pub(super) skipped: usize,
    pub(super) truncated: bool,
    pub(super) elapsed_ms: u64,
    mole_summary: Option<Result<MoleSummary, String>>,
    pub(super) mole_output: Option<String>,
    entries_scanned: usize,
}

struct TrashResult {
    moved: Vec<PathBuf>,
    failures: Vec<String>,
    bytes_moved: u64,
}

pub(super) struct MacOsCachePanel {
    report: Option<ScanReport>,
    scan_receiver: Option<Receiver<Result<ScanReport, String>>>,
    scan_progress_receiver: Option<Receiver<String>>,
    scan_progress: String,
    trash_receiver: Option<Receiver<Result<TrashResult, String>>>,
    filter: String,
    category: String,
    file_type: String,
    selected: HashSet<PathBuf>,
    confirmation_open: bool,
    notice: Option<TrashNotice>,
    error: Option<String>,
    history_events: Vec<(String, String, String)>,
}

impl Default for MacOsCachePanel {
    fn default() -> Self {
        Self {
            report: None,
            scan_receiver: None,
            scan_progress_receiver: None,
            scan_progress: String::new(),
            trash_receiver: None,
            filter: String::new(),
            category: "All categories".to_owned(),
            file_type: "All types".to_owned(),
            selected: HashSet::new(),
            confirmation_open: false,
            notice: None,
            error: None,
            history_events: Vec::new(),
        }
    }
}

impl MacOsCachePanel {
    pub(super) fn busy(&self) -> bool {
        self.scan_receiver.is_some() || self.trash_receiver.is_some()
    }

    pub(super) fn take_history_event(&mut self) -> Option<(String, String, String)> {
        if self.history_events.is_empty() {
            None
        } else {
            Some(self.history_events.remove(0))
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
        other_busy: bool,
    ) {
        self.poll(ui.ctx(), language);
        let busy = self.busy();
        let text = |key| crate::language::text(language, key);
        ui.label(text("macos_cache_description"));
        ui.horizontal(|ui| {
            let label = if self.report.is_some() {
                text("macos_cache_rescan")
            } else {
                text("macos_cache_scan")
            };
            if ui
                .add_enabled(!self.busy() && !other_busy, egui::Button::new(label))
                .clicked()
            {
                self.start_scan();
            }
            if ui
                .add_enabled(
                    !self.busy() && !self.selected.is_empty() && !other_busy,
                    egui::Button::new(
                        text("macos_cache_move_selected")
                            .replace("{count}", &self.selected.len().to_string()),
                    ),
                )
                .clicked()
            {
                self.confirmation_open = true;
            }
            if ui
                .add_enabled(
                    !self.busy() && !self.selected.is_empty(),
                    egui::Button::new(text("macos_cache_clear_selection")),
                )
                .clicked()
            {
                self.selected.clear();
            }
        });
        if self.scan_receiver.is_some() {
            let progress = if self.scan_progress.is_empty() {
                text("macos_cache_progress_scanning").to_owned()
            } else {
                localized_progress(language, &self.scan_progress)
            };
            crate::loading(ui, &progress);
        }
        if self.trash_receiver.is_some() {
            crate::loading(ui, text("macos_cache_moving"));
        }
        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), localized_error(language, error));
        }
        if let Some(notice) = &self.notice {
            if notice.failures.is_empty() {
                ui.colored_label(
                    app_material::success(),
                    text("macos_cache_move_complete")
                        .replace("{count}", &notice.moved.to_string())
                        .replace("{size}", &format_bytes(notice.bytes_moved)),
                );
            } else {
                ui.colored_label(
                    app_material::warning(),
                    text("macos_cache_move_partial")
                        .replace("{count}", &notice.moved.to_string())
                        .replace("{size}", &format_bytes(notice.bytes_moved))
                        .replace("{failed}", &notice.failures.len().to_string())
                        .replace("{reasons}", &notice.failures.join("; ")),
                );
            }
        }
        let Some(report) = self.report.as_ref() else {
            if !busy {
                ui.label(text("macos_cache_scan_prompt"));
            }
            self.show_confirmation(ui.ctx(), language, other_busy);
            return;
        };
        if let Some(summary) = &report.mole_summary {
            match summary {
                Ok(summary) => {
                    ui.colored_label(
                        app_material::success(),
                        text("macos_cache_mole_summary")
                            .replace("{version}", &summary.version)
                            .replace("{path}", &summary.executable.display().to_string())
                            .replace("{paths}", &summary.preview_paths.to_string())
                            .replace("{files}", &summary.files_added.to_string()),
                    );
                }
                Err(detail) => {
                    ui.colored_label(
                        app_material::warning(),
                        text("macos_cache_mole_unavailable").replace("{detail}", detail),
                    );
                }
            }
        }
        if let Some(output) = report
            .mole_output
            .as_deref()
            .filter(|output| !output.is_empty())
        {
            egui::CollapsingHeader::new(text("macos_cache_mole_output"))
                .default_open(false)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(180.0)
                        .show(ui, |ui| ui.monospace(output));
                });
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(
                text("macos_cache_scan_summary")
                    .replace("{elapsed}", &report.elapsed_ms.to_string())
                    .replace("{count}", &report.total_candidates.to_string())
                    .replace("{limit}", &MAX_VISIBLE_CANDIDATES.to_string()),
            );
            if report.skipped > 0 {
                ui.colored_label(
                    app_material::warning(),
                    text("macos_cache_skipped").replace("{count}", &report.skipped.to_string()),
                );
            }
            if report.truncated {
                ui.colored_label(app_material::warning(), text("macos_cache_truncated"));
            }
        });
        let categories = report
            .candidates
            .iter()
            .flat_map(|item| item.categories.iter().copied())
            .collect::<BTreeSet<_>>();
        let file_types = report
            .candidates
            .iter()
            .map(|item| item.file_type.as_str())
            .collect::<BTreeSet<_>>();
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.filter)
                    .hint_text(text("macos_cache_search"))
                    .desired_width(240.0),
            );
            egui::ComboBox::from_id_salt("unified_macos_cache_category")
                .selected_text(if self.category == "All categories" {
                    text("macos_cache_all_categories")
                } else {
                    localized_category(language, &self.category)
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.category,
                        "All categories".to_owned(),
                        text("macos_cache_all_categories"),
                    );
                    for category in &categories {
                        ui.selectable_value(
                            &mut self.category,
                            (*category).to_owned(),
                            localized_category(language, category),
                        );
                    }
                });
            egui::ComboBox::from_id_salt("unified_macos_cache_file_type")
                .selected_text(if self.file_type == "All types" {
                    text("macos_cache_all_types")
                } else {
                    localized_file_type(language, &self.file_type)
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.file_type,
                        "All types".to_owned(),
                        text("macos_cache_all_types"),
                    );
                    for file_type in &file_types {
                        ui.selectable_value(
                            &mut self.file_type,
                            (*file_type).to_owned(),
                            localized_file_type(language, file_type),
                        );
                    }
                });
        });
        let needle = self.filter.trim().to_lowercase();
        let visible = report
            .candidates
            .iter()
            .filter(|item| {
                (self.category == "All categories"
                    || item.categories.contains(&self.category.as_str()))
                    && (self.file_type == "All types" || item.file_type == self.file_type)
                    && (needle.is_empty()
                        || item.name.to_lowercase().contains(&needle)
                        || item.path.to_string_lossy().to_lowercase().contains(&needle))
            })
            .take(MAX_VISIBLE_CANDIDATES)
            .cloned()
            .collect::<Vec<_>>();
        let visible_bytes = visible
            .iter()
            .fold(0_u64, |sum, item| sum.saturating_add(item.size_bytes));
        let selected_count = self.selected.len();
        let selected_size = selected_bytes(report, &self.selected);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !visible.is_empty() && !busy && !other_busy,
                    egui::Button::new(text("macos_cache_select_visible")),
                )
                .clicked()
            {
                self.selected
                    .extend(visible.iter().map(|item| item.path.clone()));
            }
            ui.label(
                text("macos_cache_selection_summary")
                    .replace("{visible}", &visible.len().to_string())
                    .replace("{selected}", &selected_count.to_string())
                    .replace("{size}", &format_bytes(selected_size)),
            );
            if !needle.is_empty()
                || self.category != "All categories"
                || self.file_type != "All types"
            {
                ui.small(
                    text("macos_cache_filtered_size")
                        .replace("{size}", &format_bytes(visible_bytes)),
                );
            }
        });
        let mut selection_changes = Vec::new();
        egui::ScrollArea::vertical()
            .max_height(460.0)
            .show(ui, |ui| {
                for item in &visible {
                    crate::material_card(ui, theme, |ui| {
                        ui.horizontal(|ui| {
                            let mut checked = self.selected.contains(&item.path);
                            if ui
                                .add_enabled(
                                    !busy && !other_busy,
                                    egui::Checkbox::new(&mut checked, ""),
                                )
                                .changed()
                            {
                                selection_changes.push((item.path.clone(), checked));
                            }
                            ui.vertical(|ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.strong(&item.name);
                                    ui.label(
                                        text("macos_cache_item_summary")
                                            .replace(
                                                "{type}",
                                                localized_file_type(language, &item.file_type),
                                            )
                                            .replace("{size}", &format_bytes(item.size_bytes))
                                            .replace(
                                                "{safety}",
                                                safety_label(language, item.safety),
                                            ),
                                    );
                                });
                                ui.small(item.path.display().to_string());
                                ui.small(
                                    text("macos_cache_item_sources")
                                        .replace(
                                            "{categories}",
                                            &localized_categories(language, &item.categories),
                                        )
                                        .replace("{rules}", &localized_rules(language, &item.rules))
                                        .replace("{sources}", &item.modules.join(", ")),
                                );
                                for caution in &item.cautions {
                                    ui.colored_label(
                                        app_material::warning(),
                                        localized_caution(language, caution),
                                    );
                                }
                            });
                        });
                    });
                    ui.add_space(6.0);
                }
                if report.candidates.len() > MAX_VISIBLE_CANDIDATES {
                    ui.colored_label(
                        app_material::warning(),
                        text("macos_cache_more_candidates")
                            .replace("{limit}", &MAX_VISIBLE_CANDIDATES.to_string())
                            .replace("{total}", &report.candidates.len().to_string()),
                    );
                }
                if report.candidates.is_empty() {
                    ui.label(text("macos_cache_no_candidates"));
                } else if visible.is_empty() {
                    ui.label(text("macos_cache_no_matches"));
                }
            });
        for (path, checked) in selection_changes {
            if checked {
                self.selected.insert(path);
            } else {
                self.selected.remove(&path);
            }
        }
        self.show_confirmation(ui.ctx(), language, other_busy);
    }

    fn show_confirmation(&mut self, context: &egui::Context, language: Language, other_busy: bool) {
        if !self.confirmation_open {
            return;
        }
        let paths = self.selected.iter().cloned().collect::<Vec<_>>();
        let size = self
            .report
            .as_ref()
            .map(|report| selected_bytes(report, &self.selected))
            .unwrap_or_default();
        let mut open = true;
        let mut confirm = false;
        egui::Window::new(crate::language::text(language, "macos_cache_confirm_title"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                ui.label(
                    crate::language::text(language, "macos_cache_confirm_summary")
                        .replace("{count}", &paths.len().to_string())
                        .replace("{size}", &format_bytes(size)),
                );
                ui.colored_label(
                    app_material::warning(),
                    crate::language::text(language, "macos_cache_confirm_warning"),
                );
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !paths.is_empty() && !self.busy() && !other_busy,
                            egui::Button::new(crate::language::text(
                                language,
                                "macos_cache_confirm_move",
                            )),
                        )
                        .clicked()
                    {
                        confirm = true;
                    }
                    if ui
                        .button(crate::language::text(language, "macos_cache_cancel"))
                        .clicked()
                    {
                        self.confirmation_open = false;
                    }
                });
            });
        if !open {
            self.confirmation_open = false;
        }
        if confirm {
            self.confirmation_open = false;
            self.start_trash(paths);
        }
    }

    fn start_scan(&mut self) {
        if self.busy() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let (progress_sender, progress_receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(scan(|message| {
                let _ = progress_sender.send(message.to_owned());
            }));
        });
        self.scan_receiver = Some(receiver);
        self.scan_progress_receiver = Some(progress_receiver);
        self.scan_progress.clear();
        self.selected.clear();
        self.error = None;
        self.notice = None;
    }

    fn start_trash(&mut self, paths: Vec<PathBuf>) {
        if self.busy() || paths.is_empty() {
            return;
        }
        let candidates = self
            .report
            .as_ref()
            .map(|report| report.candidates.clone())
            .unwrap_or_default();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(move_to_trash(&paths, &candidates));
        });
        self.trash_receiver = Some(receiver);
        self.error = None;
        self.notice = None;
    }

    fn poll(&mut self, context: &egui::Context, language: Language) {
        if let Some(receiver) = &self.scan_progress_receiver {
            while let Ok(progress) = receiver.try_recv() {
                self.scan_progress = progress;
            }
        }
        if let Some(result) = take_result(&mut self.scan_receiver) {
            self.scan_progress_receiver = None;
            self.scan_progress.clear();
            match result {
                Ok(report) => {
                    self.report = Some(report);
                    self.selected.clear();
                }
                Err(error) => self.error = Some(error),
            }
        }
        if let Some(result) = take_result(&mut self.trash_receiver) {
            match result {
                Ok(result) => {
                    if let Some(report) = self.report.as_mut() {
                        report
                            .candidates
                            .retain(|item| !result.moved.contains(&item.path));
                    }
                    for path in &result.moved {
                        self.selected.remove(path);
                    }
                    self.history_events.push((
                        crate::language::text(language, "macos_cache_history_action").to_owned(),
                        "macOS".to_owned(),
                        crate::language::text(language, "macos_cache_history_summary")
                            .replace("{moved}", &result.moved.len().to_string())
                            .replace("{bytes}", &result.bytes_moved.to_string())
                            .replace("{failed}", &result.failures.len().to_string()),
                    ));
                    self.notice = Some(TrashNotice {
                        moved: result.moved.len(),
                        bytes_moved: result.bytes_moved,
                        failures: result.failures,
                    });
                }
                Err(error) => self.error = Some(error),
            }
        }
        if self.busy() {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }
}

fn scan(mut progress: impl FnMut(&str)) -> Result<ScanReport, String> {
    #[cfg(not(target_os = "macos"))]
    return Err("macOS cache rules are only available on macOS.".to_owned());
    #[cfg(target_os = "macos")]
    {
        let started = Instant::now();
        progress("Scanning macOS cache rules...");
        let mut report = scan_macos()?;
        progress("Checking Mole installation...");
        match super::mole::scan_with_mole(&mut progress) {
            Ok(mole_scan) => {
                let home = std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .ok_or("The current user's home directory is not available.")?
                    .canonicalize()
                    .map_err(|error| format!("Could not resolve the home directory: {error}"))?;
                let before = report.candidates.len();
                let started = Instant::now();
                scan_mole_paths(&mole_scan.paths, &home, &mut report, started);
                let added = report.candidates.len().saturating_sub(before);
                report.mole_summary = Some(Ok(MoleSummary {
                    version: mole_scan.version,
                    executable: mole_scan.executable,
                    preview_paths: mole_scan.paths.len(),
                    files_added: added,
                }));
                report.mole_output = Some(mole_scan.output);
            }
            Err(error) => {
                report.mole_summary = Some(Err(error));
            }
        }
        report.total_candidates = report.candidates.len();
        report.elapsed_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
        report.candidates.sort_by(|left, right| {
            left.folder
                .cmp(&right.folder)
                .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
        });
        Ok(report)
    }
}

#[cfg(target_os = "macos")]
fn scan_macos() -> Result<ScanReport, String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or("The current user's home directory is not available.")?;
    let home = home
        .canonicalize()
        .map_err(|error| format!("Could not resolve the home directory: {error}"))?;
    let started = Instant::now();
    let mut roots = BTreeMap::<PathBuf, BTreeSet<&'static str>>::new();
    let mut skipped = 0;
    let mut expanded_entries = 0_usize;
    let mut truncated = false;
    for rule in RULES {
        if started.elapsed() >= MAX_SCAN_TIME {
            return Err("Cache scan exceeded 30 seconds. Try again later.".to_owned());
        }
        let (paths, expanded, rule_truncated) = expand_pattern(
            &home,
            rule.pattern,
            MAX_SCAN_ENTRIES.saturating_sub(expanded_entries),
        );
        expanded_entries = expanded_entries.saturating_add(expanded);
        truncated |= rule_truncated;
        for path in paths {
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                continue;
            };
            if metadata.file_type().is_symlink() || has_symlink_component(&path, &home) {
                skipped += 1;
                continue;
            }
            let Ok(canonical) = path.canonicalize() else {
                skipped += 1;
                continue;
            };
            if !is_inside(&canonical, &home) || canonical == home || is_trash_path(&canonical) {
                skipped += 1;
                continue;
            }
            roots.entry(canonical).or_default().insert(rule.id);
        }
        if truncated {
            break;
        }
    }
    let mut candidates = BTreeMap::<PathBuf, Candidate>::new();
    let mut traversed = expanded_entries;
    'roots: for (root, root_rule_ids) in roots {
        if started.elapsed() >= MAX_SCAN_TIME {
            return Err("Cache scan exceeded 30 seconds. Try again later.".to_owned());
        }
        let root_rules = RULES
            .iter()
            .filter(|rule| root_rule_ids.contains(rule.id))
            .collect::<Vec<_>>();
        let metadata = match fs::symlink_metadata(&root) {
            Ok(metadata) => metadata,
            Err(_) => {
                skipped += 1;
                continue;
            }
        };
        if metadata.is_file() {
            add_candidate(&root, &root_rules, &home, &mut candidates, &mut skipped);
            continue;
        }
        if !metadata.is_dir() || is_package_path(&root) {
            skipped += 1;
            continue;
        }
        let mut stack = vec![root];
        while let Some(directory) = stack.pop() {
            if started.elapsed() >= MAX_SCAN_TIME || traversed >= MAX_SCAN_ENTRIES {
                truncated = true;
                break 'roots;
            }
            let entries = match fs::read_dir(&directory) {
                Ok(entries) => entries,
                Err(_) => {
                    skipped += 1;
                    continue;
                }
            };
            for entry in entries {
                traversed = traversed.saturating_add(1);
                if traversed >= MAX_SCAN_ENTRIES || started.elapsed() >= MAX_SCAN_TIME {
                    truncated = true;
                    break 'roots;
                }
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(_) => {
                        skipped += 1;
                        continue;
                    }
                };
                let path = entry.path();
                let metadata = match fs::symlink_metadata(&path) {
                    Ok(metadata) => metadata,
                    Err(_) => {
                        skipped += 1;
                        continue;
                    }
                };
                if metadata.file_type().is_symlink() {
                    continue;
                }
                if metadata.is_dir() {
                    if !is_package_path(&path) {
                        stack.push(path);
                    }
                    continue;
                }
                if metadata.is_file() {
                    add_candidate(&path, &root_rules, &home, &mut candidates, &mut skipped);
                    if candidates.len() >= MAX_CANDIDATES {
                        truncated = true;
                        break 'roots;
                    }
                }
            }
        }
    }
    let mut report = ScanReport {
        total_candidates: candidates.len(),
        candidates: candidates.into_values().collect(),
        skipped,
        truncated,
        elapsed_ms: started.elapsed().as_millis().min(u64::MAX as u128) as u64,
        entries_scanned: traversed,
        ..ScanReport::default()
    };
    report.candidates.sort_by(|left, right| {
        left.folder
            .cmp(&right.folder)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
    });
    Ok(report)
}

#[cfg(target_os = "macos")]
fn scan_mole_paths(paths: &[PathBuf], home: &Path, report: &mut ScanReport, started: Instant) {
    let rules = [&MOLE_RULE];
    let mut candidates = std::mem::take(&mut report.candidates)
        .into_iter()
        .map(|candidate| (candidate.path.clone(), candidate))
        .collect::<BTreeMap<_, _>>();
    'roots: for path in paths {
        if started.elapsed() >= MAX_SCAN_TIME
            || report.entries_scanned >= MAX_SCAN_ENTRIES
            || candidates.len() >= MAX_CANDIDATES
        {
            report.truncated = true;
            break;
        }
        if has_symlink_component(path, home) {
            report.skipped += 1;
            continue;
        }
        let Ok(canonical) = path.canonicalize() else {
            report.skipped += 1;
            continue;
        };
        if !is_inside(&canonical, home) || canonical == home || is_trash_path(&canonical) {
            report.skipped += 1;
            continue;
        }
        let Ok(metadata) = fs::symlink_metadata(&canonical) else {
            report.skipped += 1;
            continue;
        };
        if metadata.file_type().is_symlink() || is_package_path(&canonical) {
            report.skipped += 1;
            continue;
        }
        if metadata.is_file() {
            add_candidate(
                &canonical,
                &rules,
                home,
                &mut candidates,
                &mut report.skipped,
            );
            continue;
        }
        if !metadata.is_dir() {
            report.skipped += 1;
            continue;
        }
        let mut stack = vec![canonical];
        while let Some(directory) = stack.pop() {
            if started.elapsed() >= MAX_SCAN_TIME
                || report.entries_scanned >= MAX_SCAN_ENTRIES
                || candidates.len() >= MAX_CANDIDATES
            {
                report.truncated = true;
                break 'roots;
            }
            let entries = match fs::read_dir(&directory) {
                Ok(entries) => entries,
                Err(_) => {
                    report.skipped += 1;
                    continue;
                }
            };
            for entry in entries {
                report.entries_scanned = report.entries_scanned.saturating_add(1);
                if report.entries_scanned >= MAX_SCAN_ENTRIES
                    || started.elapsed() >= MAX_SCAN_TIME
                    || candidates.len() >= MAX_CANDIDATES
                {
                    report.truncated = true;
                    break 'roots;
                }
                let Ok(entry) = entry else {
                    report.skipped += 1;
                    continue;
                };
                let child = entry.path();
                let Ok(metadata) = fs::symlink_metadata(&child) else {
                    report.skipped += 1;
                    continue;
                };
                if metadata.file_type().is_symlink() {
                    continue;
                }
                if metadata.is_dir() {
                    if !is_package_path(&child) {
                        stack.push(child);
                    }
                } else if metadata.is_file() {
                    add_candidate(&child, &rules, home, &mut candidates, &mut report.skipped);
                }
            }
        }
    }
    report.total_candidates = candidates.len();
    report.candidates = candidates.into_values().collect();
}

#[cfg(target_os = "macos")]
fn add_candidate(
    path: &Path,
    root_rules: &[&Rule],
    home: &Path,
    candidates: &mut BTreeMap<PathBuf, Candidate>,
    skipped: &mut usize,
) {
    let Ok(canonical) = path.canonicalize() else {
        *skipped += 1;
        return;
    };
    if !is_inside(&canonical, home) || canonical == home || is_trash_path(&canonical) {
        return;
    }
    let Ok(metadata) = fs::symlink_metadata(&canonical) else {
        *skipped += 1;
        return;
    };
    if !metadata.is_file() || metadata.file_type().is_symlink() || is_package_path(&canonical) {
        return;
    }
    let Some(modified) = metadata.modified().ok() else {
        *skipped += 1;
        return;
    };
    let entry = candidates
        .entry(canonical.clone())
        .or_insert_with(|| Candidate {
            name: canonical
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            folder: canonical.parent().unwrap_or(home).to_path_buf(),
            path: canonical.clone(),
            size_bytes: metadata.len(),
            modified,
            file_type: canonical
                .extension()
                .map(|extension| format!(".{}", extension.to_string_lossy().to_lowercase()))
                .filter(|extension| extension.len() > 1)
                .unwrap_or_else(|| "No extension".to_owned()),
            categories: Vec::new(),
            rules: Vec::new(),
            modules: Vec::new(),
            safety: 0,
            cautions: Vec::new(),
        });
    for rule in root_rules {
        insert_unique(&mut entry.categories, rule.category);
        insert_unique(&mut entry.rules, rule.name);
        insert_unique(&mut entry.modules, rule.module);
        entry.safety = entry.safety.max(rule.safety);
        if let Some(caution) = rule.caution {
            insert_unique(&mut entry.cautions, caution);
        }
    }
}

#[cfg(target_os = "macos")]
fn has_symlink_component(path: &Path, home: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(home) else {
        return true;
    };
    let mut current = home.to_path_buf();
    for component in relative.components() {
        current.push(component);
        let Ok(metadata) = fs::symlink_metadata(&current) else {
            return true;
        };
        if metadata.file_type().is_symlink() {
            return true;
        }
    }
    false
}

fn expand_pattern(
    home: &Path,
    pattern: &str,
    maximum_entries: usize,
) -> (Vec<PathBuf>, usize, bool) {
    let expanded = if let Some(rest) = pattern.strip_prefix("~/") {
        home.join(rest)
    } else {
        PathBuf::from(pattern)
    };
    let components = expanded.components().collect::<Vec<_>>();
    let mut paths = vec![PathBuf::from("/")];
    let mut entries_seen = 0_usize;
    let mut truncated = false;
    for component in components.iter().skip(1) {
        let value = component.as_os_str().to_string_lossy();
        if value == "*" {
            let mut children = Vec::new();
            'parents: for parent in paths {
                let Ok(entries) = fs::read_dir(parent) else {
                    continue;
                };
                for entry in entries {
                    if entries_seen >= maximum_entries {
                        truncated = true;
                        break 'parents;
                    }
                    entries_seen = entries_seen.saturating_add(1);
                    if let Ok(entry) = entry {
                        children.push(entry.path());
                    }
                }
            }
            children.sort();
            paths = children;
        } else {
            paths = paths
                .into_iter()
                .map(|parent| parent.join(component))
                .collect();
        }
        if paths.is_empty() || truncated {
            break;
        }
    }
    (paths, entries_seen, truncated)
}

fn move_to_trash(paths: &[PathBuf], candidates: &[Candidate]) -> Result<TrashResult, String> {
    #[cfg(not(target_os = "macos"))]
    return Err("macOS cache rules are only available on macOS.".to_owned());
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or("The current user's home directory is not available.")?
            .canonicalize()
            .map_err(|error| format!("Could not resolve the home directory: {error}"))?;
        let candidates = candidates
            .iter()
            .map(|candidate| (candidate.path.clone(), candidate))
            .collect::<BTreeMap<_, _>>();
        let mut result = TrashResult {
            moved: Vec::new(),
            failures: Vec::new(),
            bytes_moved: 0,
        };
        for path in paths.iter().collect::<BTreeSet<_>>() {
            let Some(candidate) = candidates.get(path) else {
                result.failures.push(format!(
                    "{}: no longer matches a scan result",
                    path.display()
                ));
                continue;
            };
            let current = match path.canonicalize() {
                Ok(current) => current,
                Err(error) => {
                    result.failures.push(format!("{}: {error}", path.display()));
                    continue;
                }
            };
            let metadata = match fs::symlink_metadata(path) {
                Ok(metadata) => metadata,
                Err(error) => {
                    result.failures.push(format!("{}: {error}", path.display()));
                    continue;
                }
            };
            if current != candidate.path
                || !is_inside(&current, &home)
                || is_trash_path(&current)
                || !metadata.is_file()
                || metadata.file_type().is_symlink()
                || is_package_path(&current)
                || metadata.len() != candidate.size_bytes
                || metadata.modified().ok() != Some(candidate.modified)
            {
                result.failures.push(format!(
                    "{}: file identity or metadata changed after scanning",
                    path.display()
                ));
                continue;
            }
            match trash::delete(path) {
                Ok(()) => {
                    result.moved.push(path.clone());
                    result.bytes_moved = result.bytes_moved.saturating_add(candidate.size_bytes);
                }
                Err(error) => result.failures.push(format!("{}: {error}", path.display())),
            }
        }
        Ok(result)
    }
}

fn selected_bytes(report: &ScanReport, selected: &HashSet<PathBuf>) -> u64 {
    report
        .candidates
        .iter()
        .filter(|item| selected.contains(&item.path))
        .fold(0_u64, |sum, item| sum.saturating_add(item.size_bytes))
}

fn is_inside(path: &Path, root: &Path) -> bool {
    path != root && path.starts_with(root)
}

fn is_trash_path(path: &Path) -> bool {
    path.components().any(|component| {
        let component = component.as_os_str().to_string_lossy().to_lowercase();
        component == ".trash" || component == ".trashes" || component == ".trashcan"
    })
}

fn is_package_path(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let name = name.to_lowercase();
    [".app", ".bundle", ".framework", ".pkg", ".plugin", ".xpc"]
        .iter()
        .any(|extension| name.ends_with(extension))
}

fn insert_unique(values: &mut Vec<&'static str>, value: &'static str) {
    if !values.contains(&value) {
        values.push(value);
    }
}

fn safety_label(language: Language, safety: u8) -> &'static str {
    match safety {
        0 => crate::language::text(language, "macos_cache_safety_safe"),
        1 => crate::language::text(language, "macos_cache_safety_review"),
        _ => crate::language::text(language, "macos_cache_safety_manual"),
    }
}

fn localized_category<'a>(language: Language, category: &'a str) -> &'a str {
    let key = match category {
        "Application Cache" => "macos_cache_category_application",
        "Logs" => "macos_cache_category_logs",
        "Developer Cache" => "macos_cache_category_developer",
        "Package Cache" => "macos_cache_category_package",
        "Browser Cache" => "macos_cache_category_browser",
        "Mole Preview" => "macos_cache_category_mole",
        _ => return category,
    };
    crate::language::text(language, key)
}

fn localized_categories(language: Language, categories: &[&'static str]) -> String {
    let separator = crate::language::text(language, "cleanup_receipts_category_separator");
    categories
        .iter()
        .map(|category| localized_category(language, category))
        .collect::<Vec<_>>()
        .join(separator)
}

fn localized_file_type<'a>(language: Language, file_type: &'a str) -> &'a str {
    if file_type == "No extension" {
        crate::language::text(language, "macos_cache_no_extension")
    } else {
        file_type
    }
}

fn localized_rules(language: Language, rules: &[&'static str]) -> String {
    let separator = crate::language::text(language, "cleanup_receipts_category_separator");
    rules
        .iter()
        .map(|rule| localized_rule(language, rule))
        .collect::<Vec<_>>()
        .join(separator)
}

fn localized_rule<'a>(language: Language, rule: &'a str) -> &'a str {
    let key = match rule {
        "Mole dry-run preview" => "macos_cache_rule_mole",
        "User application caches" => "macos_cache_rule_user",
        "Application logs" => "macos_cache_rule_logs",
        "Xcode DerivedData" => "macos_cache_rule_xcode_derived",
        "Xcode Simulator caches" => "macos_cache_rule_simulator",
        "Xcode Archives" => "macos_cache_rule_xcode_archives",
        "Homebrew download cache" => "macos_cache_rule_homebrew",
        "Chrome cache" => "macos_cache_rule_chrome",
        "Chrome profile cache" => "macos_cache_rule_chrome_profile",
        "Safari cache" => "macos_cache_rule_safari",
        "Firefox HTTP cache" => "macos_cache_rule_firefox",
        "Edge cache" => "macos_cache_rule_edge",
        "Brave cache" => "macos_cache_rule_brave",
        "Arc cache" => "macos_cache_rule_arc",
        "Swift Package Manager cache" => "macos_cache_rule_swiftpm",
        "CocoaPods cache" => "macos_cache_rule_cocoapods",
        "npm package cache" => "macos_cache_rule_npm",
        "Yarn cache" => "macos_cache_rule_yarn",
        "pnpm package store" => "macos_cache_rule_pnpm",
        "Gradle dependency cache" => "macos_cache_rule_gradle",
        "Maven dependency cache" => "macos_cache_rule_maven",
        "pip download cache" => "macos_cache_rule_pip",
        "uv download cache" => "macos_cache_rule_uv",
        "Cargo registry download cache" => "macos_cache_rule_cargo",
        "JetBrains application caches" => "macos_cache_rule_jetbrains",
        "Visual Studio Code cache" => "macos_cache_rule_vscode",
        "Docker Desktop logs" => "macos_cache_rule_docker_logs",
        _ => return rule,
    };
    crate::language::text(language, key)
}

fn localized_caution<'a>(language: Language, caution: &'a str) -> &'a str {
    let key = match caution {
        "Mole identified this path. Review it carefully before cleanup." => {
            "macos_cache_caution_mole"
        }
        "Quit the related app first. Cache files may be in use." => "macos_cache_caution_app",
        "Logs can help diagnose app problems." => "macos_cache_caution_logs",
        "Quit Xcode and Simulator before cleanup." => "macos_cache_caution_xcode",
        "Archives may contain release builds and debug symbols." => "macos_cache_caution_archives",
        "Close Chrome first. Profile data is kept outside this cache folder." => {
            "macos_cache_caution_chrome"
        }
        "Packages will be downloaded again when needed." => "macos_cache_caution_redownload",
        "Dependencies will be downloaded again when needed." => "macos_cache_caution_dependencies",
        "Close JetBrains applications first." => "macos_cache_caution_jetbrains",
        "Logs can help diagnose Docker problems." => "macos_cache_caution_docker",
        _ => return caution,
    };
    crate::language::text(language, key)
}

fn localized_progress(language: Language, progress: &str) -> String {
    let key = match progress {
        "Scanning macOS cache rules..." => "macos_cache_progress_scanning",
        "Checking Mole installation..." => "macos_cache_progress_checking_mole",
        "Checking for Mole..." => "macos_cache_progress_mole_check",
        "Downloading the pinned Mole installer..." => "macos_cache_progress_mole_download",
        "Running Mole clean --dry-run..." => "macos_cache_progress_mole_run",
        "Mole preview loaded; merging its paths into the review list..." => {
            "macos_cache_progress_mole_loaded"
        }
        "Installing Mole in the current user account..." => "macos_cache_progress_mole_install",
        "Mole installer completed; checking the installed command..." => {
            "macos_cache_progress_mole_verify"
        }
        _ => return progress.to_owned(),
    };
    crate::language::text(language, key).to_owned()
}

fn localized_error(language: Language, error: &str) -> String {
    let key = match error {
        "macOS cache rules are only available on macOS." => "macos_cache_error_mac_only",
        "The current user's home directory is not available." => {
            "macos_cache_error_home_unavailable"
        }
        "Cache scan exceeded 30 seconds. Try again later." => "macos_cache_error_timeout",
        "The background macOS cache task stopped unexpectedly." => {
            "macos_cache_error_worker_stopped"
        }
        _ => {
            if let Some(detail) = error.strip_prefix("Could not resolve the home directory: ") {
                return crate::language::text(language, "macos_cache_error_home_resolve")
                    .replace("{detail}", detail);
            }
            return error.to_owned();
        }
    };
    crate::language::text(language, key).to_owned()
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn take_result<T>(receiver: &mut Option<Receiver<Result<T, String>>>) -> Option<Result<T, String>> {
    match receiver.as_ref().map(Receiver::try_recv) {
        Some(Ok(result)) => {
            *receiver = None;
            Some(result)
        }
        Some(Err(mpsc::TryRecvError::Disconnected)) => {
            *receiver = None;
            Some(Err(
                "The background macOS cache task stopped unexpectedly.".to_owned()
            ))
        }
        Some(Err(mpsc::TryRecvError::Empty)) | None => None,
    }
}
