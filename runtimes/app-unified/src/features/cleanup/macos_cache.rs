use app_material::ThemeMode;
use eframe::egui;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant, SystemTime};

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
    pub(super) mole_summary: Option<Result<String, String>>,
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
    notice: Option<Result<String, String>>,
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

    pub(super) fn show(&mut self, ui: &mut egui::Ui, theme: ThemeMode, other_busy: bool) {
        self.poll(ui.ctx());
        let busy = self.busy();
        ui.label("Scan local cache rules and Mole's dry-run preview. If Mole is missing, this scan installs the official pinned CLI under ~/.local/bin. Review file paths and risk notes before moving selected files to Trash.");
        ui.horizontal(|ui| {
            let label = if self.report.is_some() {
                "Rescan rules + Mole"
            } else {
                "Scan rules + Mole"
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
                    egui::Button::new(format!("Move {} selected to Trash…", self.selected.len())),
                )
                .clicked()
            {
                self.confirmation_open = true;
            }
            if ui
                .add_enabled(
                    !self.busy() && !self.selected.is_empty(),
                    egui::Button::new("Clear selection"),
                )
                .clicked()
            {
                self.selected.clear();
            }
        });
        if self.scan_receiver.is_some() {
            crate::loading(
                ui,
                if self.scan_progress.is_empty() {
                    "Scanning macOS cache rules..."
                } else {
                    &self.scan_progress
                },
            );
        }
        if self.trash_receiver.is_some() {
            crate::loading(ui, "Rechecking selected files and moving them to Trash...");
        }
        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(notice) = &self.notice {
            match notice {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(message) => {
                    ui.colored_label(app_material::warning(), message);
                }
            }
        }
        let Some(report) = self.report.as_ref() else {
            if !busy {
                ui.label("Run a scan to review cache candidates.");
            }
            self.show_confirmation(ui.ctx(), other_busy);
            return;
        };
        if let Some(summary) = &report.mole_summary {
            match summary {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(message) => {
                    ui.colored_label(app_material::warning(), message);
                }
            }
        }
        if let Some(output) = report
            .mole_output
            .as_deref()
            .filter(|output| !output.is_empty())
        {
            egui::CollapsingHeader::new("Mole scan output")
                .default_open(false)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(180.0)
                        .show(ui, |ui| ui.monospace(output));
                });
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(format!(
                "Scanned {} ms · {} files · showing up to {}",
                report.elapsed_ms, report.total_candidates, MAX_VISIBLE_CANDIDATES
            ));
            if report.skipped > 0 {
                ui.colored_label(
                    app_material::warning(),
                    format!("{} entries could not be checked.", report.skipped),
                );
            }
            if report.truncated {
                ui.colored_label(
                    app_material::warning(),
                    "The scan reached a safety limit; some items may not be listed.",
                );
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
                    .hint_text("Search file or folder")
                    .desired_width(240.0),
            );
            egui::ComboBox::from_id_salt("unified_macos_cache_category")
                .selected_text(&self.category)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.category,
                        "All categories".to_owned(),
                        "All categories",
                    );
                    for category in &categories {
                        ui.selectable_value(&mut self.category, (*category).to_owned(), *category);
                    }
                });
            egui::ComboBox::from_id_salt("unified_macos_cache_file_type")
                .selected_text(&self.file_type)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.file_type, "All types".to_owned(), "All types");
                    for file_type in &file_types {
                        ui.selectable_value(
                            &mut self.file_type,
                            (*file_type).to_owned(),
                            *file_type,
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
                    egui::Button::new("Select visible"),
                )
                .clicked()
            {
                self.selected
                    .extend(visible.iter().map(|item| item.path.clone()));
            }
            ui.label(format!(
                "{} visible · {} selected · {} selected size",
                visible.len(),
                selected_count,
                format_bytes(selected_size)
            ));
            if !needle.is_empty()
                || self.category != "All categories"
                || self.file_type != "All types"
            {
                ui.small(format!(
                    "Filtered preview size {}",
                    format_bytes(visible_bytes)
                ));
            }
        });
        let mut selection_changes = Vec::new();
        egui::ScrollArea::vertical().max_height(460.0).show(ui, |ui| {
            for item in &visible {
                crate::material_card(ui, theme, |ui| {
                    ui.horizontal(|ui| {
                        let mut checked = self.selected.contains(&item.path);
                        if ui.add_enabled(!busy && !other_busy, egui::Checkbox::new(&mut checked, "")).changed() {
                            selection_changes.push((item.path.clone(), checked));
                        }
                        ui.vertical(|ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.strong(&item.name);
                                ui.label(format!(
                                    "{} · {} · {}",
                                    item.file_type,
                                    format_bytes(item.size_bytes),
                                    safety_label(item.safety)
                                ));
                            });
                            ui.small(item.path.display().to_string());
                            ui.small(format!("{} · rules: {} · sources: {}", item.categories.join(", "), item.rules.join(", "), item.modules.join(", ")));
                            for caution in &item.cautions {
                                ui.colored_label(app_material::warning(), *caution);
                            }
                        });
                    });
                });
                ui.add_space(6.0);
            }
            if report.candidates.len() > MAX_VISIBLE_CANDIDATES {
                ui.colored_label(app_material::warning(), format!("Showing the first {MAX_VISIBLE_CANDIDATES} of {} candidates; narrow the filter to review others.", report.candidates.len()));
            }
            if report.candidates.is_empty() {
                ui.label("No cache candidates were found for the supported rules.");
            } else if visible.is_empty() {
                ui.label("No files match this filter.");
            }
        });
        for (path, checked) in selection_changes {
            if checked {
                self.selected.insert(path);
            } else {
                self.selected.remove(&path);
            }
        }
        self.show_confirmation(ui.ctx(), other_busy);
    }

    fn show_confirmation(&mut self, context: &egui::Context, other_busy: bool) {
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
        egui::Window::new("Move selected cache files to Trash")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                ui.label(format!("{} files · {}", paths.len(), format_bytes(size)));
                ui.colored_label(app_material::warning(), "Only selected files are moved. Each file is checked again for path, type, size, and modification time before it is sent to Trash.");
                ui.horizontal(|ui| {
                    if ui.add_enabled(!paths.is_empty() && !self.busy() && !other_busy, egui::Button::new("Confirm move to Trash")).clicked() {
                        confirm = true;
                    }
                    if ui.button("Cancel").clicked() { self.confirmation_open = false; }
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
        self.scan_progress = "Scanning macOS cache rules...".to_owned();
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

    fn poll(&mut self, context: &egui::Context) {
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
                        "macOS Cache Cleanup".to_owned(),
                        "macOS".to_owned(),
                        format!("Moved {} selected cache files to Trash (about {} bytes); {} files failed.", result.moved.len(), result.bytes_moved, result.failures.len()),
                    ));
                    if result.failures.is_empty() {
                        self.notice = Some(Ok(format!(
                            "Moved {} files to Trash (about {}).",
                            result.moved.len(),
                            format_bytes(result.bytes_moved)
                        )));
                    } else {
                        self.notice = Some(Err(format!(
                            "Moved {} files to Trash; {} failed: {}",
                            result.moved.len(),
                            result.failures.len(),
                            result.failures.join("; ")
                        )));
                    }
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
                report.mole_summary = Some(Ok(format!(
                    "Mole {} at {} · {} preview path(s) · {} file(s) added",
                    mole_scan.version,
                    mole_scan.executable.display(),
                    mole_scan.paths.len(),
                    added
                )));
                report.mole_output = Some(mole_scan.output);
            }
            Err(error) => {
                report.mole_summary = Some(Err(format!(
                    "Mole preview is unavailable; local cache rules are still shown. {error}"
                )));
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

fn safety_label(safety: u8) -> &'static str {
    match safety {
        0 => "Safe cache",
        1 => "Review first",
        _ => "Manual review",
    }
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
