//! Observe real controls and dispatch native input. The driver has read-only access to the app.
#[path = "gui_e2e/sandbox.rs"]
pub(crate) mod sandbox;

use crate::{
    archives_ui::ArchiveTab, cleanup_ui::CleanupTab, hosts::IntegrityStatus, Page, UnifiedApp,
};
use eframe::egui;
use std::{
    cell::Cell,
    path::Path,
    time::{Duration, Instant},
};

#[cfg(target_os = "macos")]
#[path = "gui_e2e/macos.rs"]
mod native;
#[cfg(target_os = "linux")]
#[path = "gui_e2e/linux.rs"]
mod native;
#[cfg(windows)]
#[path = "gui_e2e/windows.rs"]
mod native;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Control {
    Cleanup,
    EmptyFolders,
    ScanPath,
    Scan,
    ReviewTrash,
    CancelTrash,
    ConfirmTrash,
    LargeFiles,
    ScanLarge,
    ReviewLarge,
    CancelLarge,
    ConfirmLarge,
    Hosts,
    InspectHosts,
    PreviewHosts,
    ReviewHosts,
    CancelHosts,
    ConfirmHosts,
    OpenBackups,
    RefreshBackups,
    PreviewRestore,
    ReviewRestore,
    CancelRestore,
    ConfirmRestore,
    CreateBackup,
    PreviewManual,
    ReviewDelete,
    CancelDelete,
    ConfirmDelete,
    CloseBackups,
    Archives,
    CompressTab,
    InputPath,
    PreviewInput,
    Create,
    CancelCreate,
    ConfirmCreate,
    ExtractTab,
    ZipPath,
    PreviewZip,
    Extract,
    ConfirmExtract,
}

use Control::*;
const FLOW: &[Control] = &[
    Cleanup,
    EmptyFolders,
    ScanPath,
    Scan,
    ReviewTrash,
    CancelTrash,
    ReviewTrash,
    ConfirmTrash,
    LargeFiles,
    ScanLarge,
    ReviewLarge,
    CancelLarge,
    ReviewLarge,
    ConfirmLarge,
    Hosts,
    InspectHosts,
    PreviewHosts,
    ReviewHosts,
    CancelHosts,
    ReviewHosts,
    ConfirmHosts,
    OpenBackups,
    RefreshBackups,
    PreviewRestore,
    ReviewRestore,
    CancelRestore,
    ReviewRestore,
    ConfirmRestore,
    CreateBackup,
    PreviewManual,
    ReviewDelete,
    CancelDelete,
    ReviewDelete,
    ConfirmDelete,
    CloseBackups,
    Archives,
    CompressTab,
    InputPath,
    PreviewInput,
    Create,
    CancelCreate,
    Create,
    ConfirmCreate,
    ExtractTab,
    ZipPath,
    PreviewZip,
    Extract,
    ConfirmExtract,
];

#[derive(Clone, Copy)]
struct Hit {
    center: egui::Pos2,
    clicked: bool,
    focused: bool,
    #[cfg(windows)]
    hovered: bool,
    #[cfg(windows)]
    visible: egui::Rect,
}

// Only the currently requested response on the window thread is observed.
thread_local! {
    static WANTED: Cell<Option<Control>> = const { Cell::new(None) };
    static HIT: Cell<Option<Hit>> = const { Cell::new(None) };
}

pub(crate) trait Target: Sized {
    fn e2e(self, control: Control) -> Self;
    fn e2e_navigation(self, page: Page) -> Self {
        match page {
            Page::Cleanup => self.e2e(Cleanup),
            Page::Hosts => self.e2e(Hosts),
            Page::Archives => self.e2e(Archives),
            _ => self,
        }
    }
}

impl Target for egui::Response {
    fn e2e(self, control: Control) -> Self {
        if WANTED.get() == Some(control) && self.enabled() {
            let center = self.rect.center();
            if self.interact_rect.contains(center) && self.ctx.content_rect().contains(center) {
                HIT.set(Some(Hit {
                    center,
                    clicked: self.clicked_by(egui::PointerButton::Primary),
                    focused: self.has_focus(),
                    #[cfg(windows)]
                    hovered: self.hovered(),
                    #[cfg(windows)]
                    visible: self.interact_rect.intersect(self.ctx.content_rect()),
                }));
            } else if matches!(
                control,
                Cleanup
                    | Hosts
                    | Archives
                    | ReviewTrash
                    | LargeFiles
                    | ReviewLarge
                    | ReviewHosts
                    | ReviewRestore
                    | PreviewRestore
                    | PreviewManual
                    | ReviewDelete
            ) {
                self.scroll_to_me(Some(egui::Align::Center));
            }
        }
        self
    }
}

impl Control {
    fn text(self) -> Option<&'static str> {
        match self {
            ScanPath => Some("case"),
            InputPath => Some("file"),
            ZipPath => Some("file.zip"),
            _ => None,
        }
    }

    fn satisfied(self, app: &UnifiedApp) -> bool {
        use crate::hosts_backup_ui::Confirmation;
        use app_core::hosts_backup::Kind;
        let panel = &app.hosts_backups;
        let has = |kind| panel.entries.iter().any(|e| e.kind == kind);
        let selected = |kind| {
            panel
                .preview
                .as_ref()
                .is_some_and(|p| p.entry.kind == kind && p.invalid.is_none())
        };

        match self {
            Cleanup => app.page == Page::Cleanup,
            EmptyFolders => app.cleanup_tab == CleanupTab::EmptyFolders,
            ScanPath => Some(app.cleanup_path.as_str()) == self.text(),
            Scan => app.empty_folder_report.as_ref().is_some_and(|report| {
                report.total_count == 1
                    && report.skipped_directories == 0
                    && report.folders == [report.root.join("empty")]
                    && Path::new("case")
                        .canonicalize()
                        .is_ok_and(|p| p == report.root)
            }),
            ReviewTrash => app
                .confirm_empty_folder_trash
                .as_ref()
                .is_some_and(|p| Path::new("case/empty").canonicalize().as_ref().ok() == Some(p)),
            CancelTrash => {
                app.confirm_empty_folder_trash.is_none()
                    && app.pending_empty_folder_trash.is_none()
                    && Path::new("case/empty").is_dir()
                    && !Path::new("isolated/trash/empty").exists()
            }
            ConfirmTrash => {
                matches!(app.empty_folder_trash_notice, Some(Ok(_)))
                    && !Path::new("case/empty").exists()
                    && Path::new("isolated/trash/empty").is_dir()
                    && app
                        .empty_folder_report
                        .as_ref()
                        .is_some_and(|r| r.total_count == 0 && r.skipped_directories == 0)
            }
            LargeFiles => app.cleanup_tab == CleanupTab::LargeFiles,
            ScanLarge => app.cleanup_report.as_ref().is_some_and(|r| {
                r.matching_count == 1
                    && r.skipped_directories == 0
                    && r.files.len() == 1
                    && r.files[0].size == 100 * 1024 * 1024
                    && r.files[0].path == r.root.join("large.bin")
                    && Path::new("case").canonicalize().is_ok_and(|p| p == r.root)
            }),
            ReviewLarge => app.confirm_large_file_trash.as_ref().is_some_and(|file| {
                Path::new("case/large.bin").canonicalize().as_ref().ok() == Some(&file.path)
            }),
            CancelLarge => {
                app.confirm_large_file_trash.is_none()
                    && app.pending_large_file_trash.is_none()
                    && Path::new("case/large.bin").is_file()
                    && !Path::new("isolated/trash/large.bin").exists()
            }
            ConfirmLarge => {
                matches!(app.large_file_trash_notice, Some(Ok(_)))
                    && !Path::new("case/large.bin").exists()
                    && Path::new("isolated/trash/large.bin").is_file()
                    && app
                        .cleanup_report
                        .as_ref()
                        .is_some_and(|r| r.matching_count == 0 && r.skipped_directories == 0)
            }
            Hosts => app.page == Page::Hosts,
            InspectHosts => integrity(app, IntegrityStatus::NotManaged),
            PreviewHosts => app.hosts_preview.as_ref().is_some_and(|p| {
                p.applied.len() == 1
                    && p.conflicts.len() == 1
                    && p.conflicts[0].hostname == "keep.test"
            }),
            ReviewHosts => app.confirm_hosts_apply,
            CancelHosts => {
                !app.confirm_hosts_apply
                    && app.pending_hosts_apply.is_none()
                    && !Path::new("isolated/backups").exists()
                    && !Path::new("isolated/fingerprint").exists()
            }
            ConfirmHosts => {
                matches!(app.hosts_notice, Some(Ok(_)))
                    && integrity(app, IntegrityStatus::Intact)
                    && Path::new("isolated/backups").is_dir()
                    && Path::new("isolated/fingerprint").is_file()
            }
            OpenBackups | RefreshBackups => {
                panel.active && panel.ready() && panel.entries.len() == 1 && has(Kind::Update)
            }
            PreviewRestore => selected(Kind::Update),
            ReviewRestore => panel.confirm == Some(Confirmation::Restore),
            CancelRestore => {
                panel.confirm.is_none()
                    && selected(Kind::Update)
                    && panel.entries.len() == 1
                    && integrity(app, IntegrityStatus::Intact)
            }
            ConfirmRestore => {
                panel.ready()
                    && panel.entries.len() == 2
                    && has(Kind::Restore)
                    && has(Kind::Update)
                    && integrity(app, IntegrityStatus::NotManaged)
                    && !Path::new("isolated/fingerprint").exists()
            }
            CreateBackup => panel.ready() && panel.entries.len() == 3 && has(Kind::Manual),
            PreviewManual => selected(Kind::Manual),
            ReviewDelete => panel.confirm == Some(Confirmation::Delete),
            CancelDelete => {
                panel.confirm.is_none() && selected(Kind::Manual) && panel.entries.len() == 3
            }
            ConfirmDelete => {
                panel.ready()
                    && panel.entries.len() == 2
                    && !has(Kind::Manual)
                    && has(Kind::Restore)
                    && has(Kind::Update)
            }
            CloseBackups => !panel.active,
            Archives => app.page == Page::Archives,
            CompressTab => app.archive_tab == ArchiveTab::Compress,
            InputPath => Some(app.compression_path.as_str()) == self.text(),
            PreviewInput => app
                .compression_preview
                .as_ref()
                .is_some_and(|p| p.file_count == 1 && p.total_bytes == 32),
            Create => app.confirm_compression,
            CancelCreate => {
                !app.confirm_compression
                    && app.pending_compression.is_none()
                    && !Path::new("file.zip").exists()
            }
            ConfirmCreate => {
                matches!(app.compression_notice, Some(Ok(_))) && Path::new("file.zip").is_file()
            }
            ExtractTab => app.archive_tab == ArchiveTab::Extract,
            ZipPath => Some(app.archive_path.as_str()) == self.text(),
            PreviewZip => app
                .archive_preview
                .as_ref()
                .is_some_and(|p| p.entries == ["file"] && p.declared_bytes == 32),
            Extract => app.confirm_archive_extract,
            ConfirmExtract => matches!(app.archive_notice, Some(Ok(_))),
        }
    }
}

fn integrity(app: &UnifiedApp, status: IntegrityStatus) -> bool {
    app.hosts_integrity_report.as_ref().is_some_and(|r| {
        r.status == status
            && sandbox::root()
                .is_some_and(|root| Path::new(&r.hosts_path) == root.join("isolated/hosts"))
    })
}

pub(super) struct Driver {
    index: usize,
    started: Option<Instant>,
    center: Option<egui::Pos2>,
    stable: u8,
    sent: bool,
    clicked: bool,
    releases: usize,
    backspaces: usize,
}

impl Driver {
    pub(super) fn new() -> Self {
        WANTED.set(Some(FLOW[0]));
        Self {
            index: 0,
            started: None,
            center: None,
            stable: 0,
            sent: false,
            clicked: false,
            releases: 0,
            backspaces: 0,
        }
    }

    pub(super) fn observe(&mut self, events: &[egui::Event]) {
        for event in events {
            match event {
                egui::Event::PointerButton {
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } => self.releases += 1,
                egui::Event::Key {
                    key: egui::Key::Backspace,
                    pressed: true,
                    ..
                } => self.backspaces += 1,
                _ => {}
            }
        }
    }

    pub(super) fn advance(
        &mut self,
        app: &UnifiedApp,
        ctx: &egui::Context,
    ) -> Result<bool, String> {
        ctx.request_repaint_after(Duration::from_millis(35));
        #[cfg(windows)]
        if self.index == 0 && self.started.is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
        let target = FLOW[self.index];
        let hit = HIT.take();
        let elapsed = self.started.get_or_insert_with(Instant::now).elapsed();
        if elapsed > Duration::from_secs(12) {
            return Err(format!("timeout at {target:?}, page={:?}, center={:?}, pointer={:?}, sent={}, clicked={}, releases={}, backspaces={}",
                app.page, hit.map(|h| h.center), ctx.pointer_hover_pos(), self.sent, self.clicked, self.releases, self.backspaces));
        }
        if !self.sent {
            let Some(hit) = hit else { return Ok(false) };
            if self.center != Some(hit.center) {
                self.center = Some(hit.center);
                self.stable = 0;
            }
            self.stable = self.stable.saturating_add(1);
            if self.stable < 4 || elapsed < Duration::from_millis(180) {
                return Ok(false);
            }
            #[cfg(target_os = "macos")]
            if !native::window_ready(self.stable % 10 == 0) {
                return Ok(false);
            }
            // SetCursorPos updates the OS cursor before WM_MOUSEMOVE reaches the widget.
            // Wait for its hover response in a subsequent frame before sending either button event.
            #[cfg(windows)]
            if !native::pointer_ready(
                hit.visible,
                ctx.pixels_per_point(),
                ctx.pointer_hover_pos().filter(|_| hit.hovered),
            )? {
                return Ok(false);
            }
            native::click(hit.center, ctx.pixels_per_point())?;
            self.sent = true;
            return Ok(false);
        }
        if !self.clicked {
            let Some(hit) = hit else { return Ok(false) };
            if self.releases <= self.index
                || !hit.clicked && !(target.text().is_some() && hit.focused)
            {
                return Ok(false);
            }
            self.clicked = true;
            if let Some(text) = target.text() {
                if !hit.focused {
                    return Err(format!("{target:?} did not receive keyboard focus"));
                }
                native::type_text(text)?;
                return Ok(false);
            }
        }
        if !target.satisfied(app) {
            return Ok(false);
        }
        println!("OSXUTILITY_E2E {target:?}");
        self.index += 1;
        WANTED.set(FLOW.get(self.index).copied());
        if self.index == FLOW.len() {
            if self.releases != FLOW.len() || self.backspaces != 3 {
                return Err("unexpected native input counts".into());
            }
            println!(
                "OSXUTILITY_E2E {} {} {}",
                native::BACKEND,
                self.releases,
                self.backspaces
            );
            return Ok(true);
        }
        self.started = None;
        self.center = None;
        self.sent = false;
        self.clicked = false;
        Ok(false)
    }
}
