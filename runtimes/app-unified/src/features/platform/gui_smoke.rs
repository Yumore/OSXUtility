//! Drive the packaged application through its regular UI, worker and paint paths.
use crate::{
    archives_ui::ArchiveTab, cleanup_ui::CleanupTab, user_preferences::UserPreferences, Page,
    UnifiedApp,
};
use eframe::egui;
use sha2::{Digest, Sha256};
use std::{cell::Cell, fs, path::PathBuf, rc::Rc};

const DATA: &[u8] = b"OSXUtility archive round trip\0\xff\n";
const FILE: &str = "sample.txt";

// Called before constructing the event loop or starting worker threads.
pub(super) fn isolated_profile() -> tempfile::TempDir {
    let profile = tempfile::tempdir().expect("create smoke profile");
    for key in [
        "HOME",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_CACHE_HOME",
        "XDG_STATE_HOME",
    ] {
        std::env::set_var(key, profile.path());
    }
    profile
}

pub(super) fn preferences() -> UserPreferences {
    UserPreferences {
        automatic_update_checks: false,
        #[cfg(windows)]
        ccleaner_auto_save: false,
        #[cfg(windows)]
        ccleaner_legacy_migration_acknowledged: true,
        ..Default::default()
    }
}

#[derive(Default, Debug, PartialEq)]
enum Step {
    #[default]
    Overview,
    Scan,
    Hosts,
    Inputs,
    Compress,
    Preview,
    Extract,
    Done,
}

#[derive(Default)]
pub(super) struct Smoke {
    completed: Rc<Cell<bool>>,
    e2e: Option<crate::gui_e2e::Driver>,
    step: Step,
    waiting_for_pixels: bool,
    fixture: Option<tempfile::TempDir>,
    archive: PathBuf,
    extracted: PathBuf,
}

impl Smoke {
    pub(super) fn new(completed: Rc<Cell<bool>>, e2e: bool) -> Self {
        Self {
            completed,
            e2e: e2e.then(crate::gui_e2e::Driver::new),
            ..Default::default()
        }
    }

    pub(super) fn raw_input(&mut self, input: &mut egui::RawInput) {
        input.dropped_files.clear();
        if let Some(driver) = &mut self.e2e {
            driver.observe(&input.events);
        } else {
            input
                .events
                .retain(|event| matches!(event, egui::Event::Screenshot { .. }));
        }
    }

    pub(super) fn update(&mut self, app: &mut UnifiedApp, ctx: &egui::Context) {
        if self.step == Step::Done {
            return;
        }
        if let Some(driver) = &mut self.e2e {
            match driver.advance(app, ctx) {
                Ok(false) => return,
                Ok(true) => self.completed.set(true),
                Err(error) => eprintln!("GUI E2E failed: {error}"),
            }
            self.step = Step::Done;
        } else if let Err(error) = self.advance(app, ctx) {
            eprintln!("GUI smoke failed at {:?}: {error}", self.step);
            self.step = Step::Done;
        }
        if self.step == Step::Done {
            app.quit_application_window(ctx);
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
    }

    fn advance(
        &mut self,
        app: &mut UnifiedApp,
        ctx: &egui::Context,
    ) -> Result<(), Box<dyn std::error::Error>> {
        match self.step {
            Step::Overview => {
                if !app.platform.snapshot.supported || app.platform.capabilities.is_empty() {
                    return Err("platform detection failed".into());
                }
                if ctx.cumulative_frame_nr() < 2 || !self.painted(ctx, app.page, Page::Overview)? {
                    return Ok(());
                }
                let fixture = tempfile::tempdir()?;
                fs::create_dir(fixture.path().join("empty"))?;
                fs::write(fixture.path().join(FILE), DATA)?;
                app.cleanup_path = fixture.path().to_string_lossy().into_owned();
                self.fixture = Some(fixture);
                app.page = Page::Cleanup;
                app.cleanup_tab = CleanupTab::EmptyFolders;
                app.start_empty_folder_scan();
                self.step = Step::Scan;
            }
            Step::Scan if app.pending_empty_folder_scan.is_none() => {
                let report = app
                    .empty_folder_report
                    .as_ref()
                    .ok_or("missing cleanup result")?;
                let root = self.fixture.as_ref().unwrap().path().canonicalize()?;
                if report.total_count != 1
                    || report.skipped_directories != 0
                    || report.folders != [root.join("empty")]
                {
                    return Err("unexpected empty-folder scan result".into());
                }
                if !self.painted(ctx, app.page, Page::Cleanup)? {
                    return Ok(());
                }
                app.page = Page::Hosts;
                app.start_hosts_integrity_check();
                self.step = Step::Hosts;
            }
            Step::Hosts if app.pending_hosts_integrity.is_none() => {
                let report = app
                    .hosts_integrity_report
                    .as_ref()
                    .ok_or("Hosts integrity check failed")?;
                if report.hosts_path.is_empty() {
                    return Err("missing Hosts path".into());
                }
                if !self.painted(ctx, app.page, Page::Hosts)? {
                    return Ok(());
                }
                app.page = Page::Archives;
                app.archive_tab = ArchiveTab::Compress;
                app.compression_inputs = vec![self.fixture.as_ref().unwrap().path().join(FILE)];
                app.inspect_compression_input();
                self.step = Step::Inputs;
            }
            Step::Inputs if app.pending_compression_preview.is_none() => {
                let preview = app
                    .compression_preview
                    .as_ref()
                    .ok_or("compression preview failed")?;
                if preview.file_count != 1 || preview.total_bytes != DATA.len() as u64 {
                    return Err("unexpected compression input".into());
                }
                if !self.painted(ctx, app.page, Page::Archives)? {
                    return Ok(());
                }
                self.archive = preview.output.clone();
                app.compress_input();
                self.step = Step::Compress;
            }
            Step::Compress if app.pending_compression.is_none() => {
                if !matches!(app.compression_notice, Some(Ok(_))) || !self.archive.is_file() {
                    return Err("ZIP creation failed".into());
                }
                app.archive_tab = ArchiveTab::Extract;
                app.archive_path = self.archive.to_string_lossy().into_owned();
                app.inspect_archive();
                self.step = Step::Preview;
            }
            Step::Preview if app.pending_archive_preview.is_none() => {
                let preview = app.archive_preview.as_ref().ok_or("ZIP preview failed")?;
                if preview.entries != [FILE] || preview.declared_bytes != DATA.len() as u64 {
                    return Err("unexpected ZIP contents".into());
                }
                if !self.painted(ctx, app.page, Page::Archives)? {
                    return Ok(());
                }
                self.extracted = preview.output_dir.join(FILE);
                app.extract_archive();
                self.step = Step::Extract;
            }
            Step::Extract if app.pending_archive_extract.is_none() => {
                if !matches!(app.archive_notice, Some(Ok(_))) || fs::read(&self.extracted)? != DATA
                {
                    return Err("ZIP round trip failed".into());
                }
                self.fixture.take().unwrap().close()?;
                self.completed.set(true);
                println!("OSXUTILITY_SMOKE zip-roundtrip {}", DATA.len());
                self.step = Step::Done;
            }
            _ => {}
        }
        Ok(())
    }

    fn painted(
        &mut self,
        ctx: &egui::Context,
        actual: Page,
        expected: Page,
    ) -> Result<bool, &'static str> {
        if actual != expected {
            return Err("unexpected active page");
        }
        if !self.waiting_for_pixels {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
            self.waiting_for_pixels = true;
            return Ok(false);
        }
        let image = ctx.input(|input| {
            input.events.iter().find_map(|event| match event {
                egui::Event::Screenshot {
                    viewport_id: egui::ViewportId::ROOT,
                    image,
                    ..
                } => Some(image.clone()),
                _ => None,
            })
        });
        let Some(image) = image else { return Ok(false) };
        self.waiting_for_pixels = false;
        let [width, height] = image.size;
        let mut hash = Sha256::new();
        let mut colors = std::collections::HashSet::new();
        for pixel in &image.pixels {
            if colors.len() < 32 {
                colors.insert(pixel.to_array());
            }
            hash.update(pixel.to_array());
        }
        if width < 640 || height < 400 || colors.len() < 16 {
            return Err("empty or undersized native framebuffer");
        }
        println!(
            "OSXUTILITY_SMOKE {:?} {width}x{height} {:x}",
            self.step,
            hash.finalize()
        );
        Ok(true)
    }
}
