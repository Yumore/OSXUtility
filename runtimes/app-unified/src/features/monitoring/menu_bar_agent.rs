use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tempfile::NamedTempFile;

const LABEL: &str = "com.yumore.osxutility.unified.menubar";
const PLIST_NAME: &str = "com.yumore.osxutility.unified.menubar.plist";
const HELPER_BUNDLE_ID: &str = "com.yumore.OSXUtility.MenuBarAgent";
const HELPER_BUNDLE_NAME: &str = "OSXUtilityMenuBarAgent.app";
const HELPER_EXECUTABLE_NAME: &str = "OSXUtilityMenuBarAgent";
const LEGACY_LABEL: &str = "com.yumore.OSXUtility.MenuBarAgent.local";
const LEGACY_PLIST_NAME: &str = "com.yumore.OSXUtility.MenuBarAgent.local.plist";
const LEGACY_HELPER_BUNDLE_ID: &str = HELPER_BUNDLE_ID;
const MAX_PLIST_BYTES: u64 = 64 * 1024;
const COMMAND_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Default)]
pub(super) struct Status {
    pub(super) installed: bool,
    pub(super) loaded: bool,
    pub(super) running: bool,
    pub(super) stale: bool,
}

pub(super) fn status() -> Result<Status, String> {
    let path = plist_path()?;
    if !validate_launch_agents_directory(&path)? {
        return Ok(Status::default());
    }
    let Some(bytes) = read_plist_if_present(&path)? else {
        return Ok(Status::default());
    };
    let target = launch_target()?;
    let output = run_launchctl(&["print", &target])?;
    let executable = agent_executable_from_plist(&bytes)?;
    Ok(Status {
        installed: true,
        loaded: output.0.success(),
        running: output.0.success() && output.1.contains("state = running"),
        stale: !is_valid_helper_executable(&executable).unwrap_or(false),
    })
}

pub(super) fn set_enabled(enabled: bool) -> Result<Status, String> {
    if let Err(error) = remove_legacy_local_agent() {
        eprintln!("Could not migrate the previous menu bar login item: {error}");
    }
    let path = plist_path()?;
    if !enabled {
        if !validate_launch_agents_directory(&path)? {
            return Ok(Status::default());
        }
        let Some(original) = read_plist_if_present(&path)? else {
            return Ok(Status::default());
        };
        let target = launch_target()?;
        let (launch_status, _) = run_launchctl(&["print", &target])?;
        let currently_loaded = launch_status.success();
        fs::remove_file(&path)
            .map_err(|error| format!("Could not remove the menu bar login item: {error}"))?;
        if currently_loaded {
            if let Err(error) = run_launchctl(&["bootout", &target]).and_then(|(status, output)| {
                if status.success() {
                    Ok(())
                } else {
                    Err(format!("launchctl bootout failed: {}", output.trim()))
                }
            }) {
                let restore = atomic_write(&path, &original, false);
                if let (Ok(domain), Ok(plist)) = (launch_domain(), path_text(&path)) {
                    let _ = run_launchctl(&["bootstrap", &domain, &plist]);
                }
                return Err(match restore {
                    Ok(()) => error,
                    Err(restore_error) => {
                        format!("{error}; could not restore the login item: {restore_error}")
                    }
                });
            }
        }
        return Ok(Status::default());
    }

    let executable = bundled_agent_executable()?;
    let desired = launch_plist(&executable)?;
    let previous = read_plist_if_present(&path)?;
    let was_loaded = if previous.is_some() {
        let target = launch_target()?;
        let (status, _) = run_launchctl(&["print", &target])?;
        status.success()
    } else {
        false
    };
    if previous.as_deref() != Some(desired.as_slice()) {
        if was_loaded {
            let target = launch_target()?;
            run_launchctl(&["bootout", &target])?;
        }
        if let Err(error) = ensure_launch_agents_directory(&path)
            .and_then(|()| atomic_write(&path, &desired, previous.is_some()))
        {
            if was_loaded {
                if let (Ok(domain), Ok(plist)) = (launch_domain(), path_text(&path)) {
                    let _ = run_launchctl(&["bootstrap", &domain, &plist]);
                }
            }
            return Err(error);
        }
    } else if was_loaded {
        return status();
    }

    let domain = launch_domain()?;
    let plist = path_text(&path)?;
    let bootstrap = run_launchctl(&["bootstrap", &domain, &plist]);
    if let Err(error) = bootstrap.and_then(|(status, output)| {
        if status.success() {
            Ok(())
        } else {
            Err(format!("launchctl bootstrap failed: {}", output.trim()))
        }
    }) {
        match previous {
            Some(bytes) => {
                let _ = atomic_write(&path, &bytes, true);
                let _ = run_launchctl(&["bootstrap", &domain, &plist]);
            }
            None => {
                let _ = fs::remove_file(&path);
            }
        }
        return Err(error);
    }
    status()
}

pub(super) fn remove_legacy_local_agent() -> Result<(), String> {
    let path = home_directory()?
        .join("Library/LaunchAgents")
        .join(LEGACY_PLIST_NAME);
    if !validate_launch_agents_directory(&path)? {
        return Ok(());
    }
    let original = read_legacy_plist(&path)?;
    let (label, arguments) = parse_legacy_plist(&original)?;
    let expected_executable = home_directory()?.join(
        "Library/Application Support/OSXUtility/OSXUtilityMenuBarAgent.app/Contents/MacOS/OSXUtilityMenuBarAgent",
    );
    if label != LEGACY_LABEL || arguments.as_slice() != [path_text(&expected_executable)?] {
        return Err(
            "The previous menu bar login item is not recognized; it was left untouched.".to_owned(),
        );
    }
    validate_legacy_helper_bundle(&expected_executable)?;

    let target = format!("{}/{}", launch_domain()?, LEGACY_LABEL);
    let (status, _) = run_launchctl(&["print", &target])?;
    if status.success() {
        let (status, output) = run_launchctl(&["bootout", &target])?;
        if !status.success() {
            return Err(format!(
                "Could not stop the previous menu bar login item: {}",
                output.trim()
            ));
        }
    }
    let current = read_legacy_plist(&path)?;
    if current != original {
        return Err(
            "The previous menu bar login item changed during migration; it was left untouched."
                .to_owned(),
        );
    }
    fs::remove_file(path)
        .map_err(|error| format!("Could not remove the previous menu bar login item: {error}"))
}

pub(super) fn run() -> Result<(), String> {
    use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};

    let mut builder = winit::event_loop::EventLoop::<AgentEvent>::with_user_event();
    builder.with_activation_policy(ActivationPolicy::Accessory);
    let event_loop = builder
        .build()
        .map_err(|error| format!("Could not start the menu bar event loop: {error}"))?;
    let proxy = event_loop.create_proxy();
    let menu_proxy = proxy.clone();
    tray_icon::menu::MenuEvent::set_event_handler(Some(move |event| {
        let _ = menu_proxy.send_event(AgentEvent::Menu(event));
    }));
    let mut application = AgentApplication {
        tray: None,
        previous_snapshot: None,
        previous_sample_at: None,
        next_refresh: Instant::now(),
        next_process_refresh: Instant::now(),
        next_preferences_refresh: Instant::now(),
        language: crate::user_preferences::UserPreferences::load()
            .map(|(preferences, _)| preferences.language)
            .unwrap_or(crate::language::Language::System),
        event_proxy: proxy,
        process_count: 0,
        processes_by_memory: Vec::new(),
        purging_memory: false,
        purge_status: None,
    };
    event_loop
        .run_app(&mut application)
        .map_err(|error| format!("Menu bar event loop failed: {error}"))
}

enum AgentEvent {
    Menu(tray_icon::menu::MenuEvent),
    PurgeFinished(Result<(), String>),
}

struct AgentApplication {
    tray: Option<crate::menu_bar_tray::MenuBarTray>,
    previous_snapshot: Option<crate::monitoring::Snapshot>,
    previous_sample_at: Option<Instant>,
    next_refresh: Instant,
    next_process_refresh: Instant,
    next_preferences_refresh: Instant,
    language: crate::language::Language,
    event_proxy: winit::event_loop::EventLoopProxy<AgentEvent>,
    process_count: usize,
    processes_by_memory: Vec<crate::monitoring::ProcessRow>,
    purging_memory: bool,
    purge_status: Option<crate::menu_bar_tray::PurgeStatus>,
}

impl AgentApplication {
    fn refresh(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        let now = Instant::now();
        if now >= self.next_preferences_refresh {
            match crate::user_preferences::UserPreferences::load() {
                Ok((preferences, warning)) => {
                    self.language = preferences.language;
                    if let Some(error) = warning {
                        eprintln!("OSXUtility menu bar preferences not saved: {error}");
                    }
                }
                Err(error) => eprintln!("OSXUtility menu bar language could not be read: {error}"),
            }
            self.next_preferences_refresh = now + Duration::from_secs(5);
        }
        let (settings, settings_error) = match crate::menu_bar_settings::load() {
            Ok((settings, _)) => (settings, None),
            Err(error) => {
                let mut disabled = crate::menu_bar_settings::MenuBarSettings::default();
                disabled.enabled = false;
                disabled.metrics.clear();
                (disabled, Some(error))
            }
        };
        let mut snapshot = if settings.enabled && settings.has_supported_metric() {
            match crate::monitoring::sample_menu_bar(settings.needs_accelerator_sample()) {
                Ok(snapshot) => Some(snapshot),
                Err(error) => {
                    eprintln!("OSXUtility menu bar sampling failed: {error}");
                    None
                }
            }
        } else {
            None
        };
        let monitoring_active = settings.enabled && settings.has_supported_metric();
        if !monitoring_active {
            self.process_count = 0;
            self.processes_by_memory.clear();
            self.next_process_refresh = now + Duration::from_secs(5);
        } else if now >= self.next_process_refresh {
            match crate::monitoring::sample_menu_bar_processes() {
                Ok((count, processes)) => {
                    self.process_count = count;
                    self.processes_by_memory = processes;
                }
                Err(error) => eprintln!("OSXUtility menu bar process sampling failed: {error}"),
            }
            self.next_process_refresh = now + Duration::from_secs(5);
        }
        if let Some(snapshot) = snapshot.as_mut() {
            snapshot.process_count = self.process_count;
            snapshot
                .processes_by_memory
                .clone_from(&self.processes_by_memory);
        }
        let sampled_at = Instant::now();
        if let (Some(current), Some(previous), Some(previous_at)) = (
            snapshot.as_mut(),
            self.previous_snapshot.as_ref(),
            self.previous_sample_at,
        ) {
            crate::monitoring::apply_network_rates(
                current,
                previous,
                sampled_at.duration_since(previous_at).as_secs_f64(),
            );
        }
        if let Some(error) = settings_error {
            eprintln!("OSXUtility menu bar settings could not be read: {error}");
        }
        if self.tray.is_none() {
            match crate::menu_bar_tray::MenuBarTray::install_background(self.language) {
                Ok(tray) => self.tray = Some(tray),
                Err(error) => eprintln!("OSXUtility menu bar item failed: {error}"),
            }
        }
        if let Some(tray) = self.tray.as_mut() {
            if let Err(error) = tray.update(
                snapshot.as_ref(),
                &settings,
                true,
                self.language,
                self.purging_memory,
                self.purge_status,
            ) {
                eprintln!("OSXUtility menu bar item update failed: {error}");
            }
        }
        self.previous_snapshot = snapshot;
        self.previous_sample_at = self.previous_snapshot.as_ref().map(|_| sampled_at);
        self.next_refresh = Instant::now() + Duration::from_secs(2);
        event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(self.next_refresh));
    }
}

impl winit::application::ApplicationHandler<AgentEvent> for AgentApplication {
    fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        self.refresh(event_loop);
    }

    fn user_event(&mut self, event_loop: &winit::event_loop::ActiveEventLoop, event: AgentEvent) {
        match event {
            AgentEvent::Menu(event) => {
                let action = self
                    .tray
                    .as_ref()
                    .and_then(|tray| tray.action_for_event(&event));
                match action {
                    Some(crate::menu_bar_tray::MenuBarAction::OpenApplication) => {
                        if let Err(error) = Command::new("/usr/bin/open")
                            .args(["-b", "com.yumore.osxutility.unified"])
                            .spawn()
                        {
                            eprintln!("Could not open OSXUtility: {error}");
                        }
                    }
                    Some(crate::menu_bar_tray::MenuBarAction::PurgeMemory) => {
                        if !self.purging_memory {
                            self.purging_memory = true;
                            self.purge_status = None;
                            crate::operation_log::record(
                                "[Menu Bar] Requesting administrator authorization for memory purge.",
                            );
                            let proxy = self.event_proxy.clone();
                            std::thread::spawn(move || {
                                let result = crate::monitoring::purge_memory();
                                match &result {
                                    Ok(()) => crate::operation_log::record(
                                        "[Menu Bar] Memory purge completed.",
                                    ),
                                    Err(error) => crate::operation_log::record(&format!(
                                        "[Menu Bar] Memory purge failed: {error}"
                                    )),
                                }
                                let _ = proxy.send_event(AgentEvent::PurgeFinished(result));
                            });
                            self.refresh(event_loop);
                        }
                    }
                    Some(crate::menu_bar_tray::MenuBarAction::QuitApplication) => {
                        match set_enabled(false) {
                            Ok(_) => event_loop.exit(),
                            Err(error) => {
                                eprintln!("Could not remove the menu bar login item: {error}");
                            }
                        }
                    }
                    None => {}
                }
            }
            AgentEvent::PurgeFinished(result) => {
                self.purging_memory = false;
                self.purge_status = Some(if result.is_ok() {
                    crate::menu_bar_tray::PurgeStatus::Completed
                } else {
                    crate::menu_bar_tray::PurgeStatus::Failed
                });
                if let Err(error) = result {
                    eprintln!("OSXUtility menu bar memory purge failed: {error}");
                }
                self.refresh(event_loop);
            }
        }
    }

    fn window_event(
        &mut self,
        _: &winit::event_loop::ActiveEventLoop,
        _: winit::window::WindowId,
        _: winit::event::WindowEvent,
    ) {
    }

    fn about_to_wait(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        if Instant::now() >= self.next_refresh {
            self.refresh(event_loop);
        } else {
            event_loop
                .set_control_flow(winit::event_loop::ControlFlow::WaitUntil(self.next_refresh));
        }
    }
}

fn bundled_agent_executable() -> Result<PathBuf, String> {
    let executable = std::env::current_exe()
        .map_err(|error| format!("Could not locate OSXUtility: {error}"))?
        .canonicalize()
        .map_err(|error| format!("Could not resolve the OSXUtility app path: {error}"))?;
    let contents = executable
        .parent()
        .and_then(Path::parent)
        .ok_or("OSXUtility must run from a packaged .app bundle to install its login item.")?;
    let main_info = read_bounded_file(&contents.join("Info.plist"), MAX_PLIST_BYTES)?;
    let main_info =
        std::str::from_utf8(&main_info).map_err(|_| "OSXUtility Info.plist is invalid.")?;
    if !main_info
        .contains("<key>CFBundleIdentifier</key><string>com.yumore.osxutility.unified</string>")
    {
        return Err("This is not the OSXUtility Unified app bundle.".to_owned());
    }
    let helper_bundle = contents.join("Library/LoginItems").join(HELPER_BUNDLE_NAME);
    let helper_contents = helper_bundle.join("Contents");
    let info_path = helper_contents.join("Info.plist");
    let info = read_bounded_file(&info_path, MAX_PLIST_BYTES)?;
    let info = std::str::from_utf8(&info).map_err(|_| "Menu bar helper Info.plist is invalid.")?;
    if !info.contains(&format!(
        "<key>CFBundleIdentifier</key><string>{HELPER_BUNDLE_ID}</string>"
    )) || !info.contains("<key>LSUIElement</key><true/>")
    {
        return Err("The packaged menu bar helper bundle is invalid.".to_owned());
    }
    let helper_executable = helper_contents.join("MacOS").join(HELPER_EXECUTABLE_NAME);
    if !is_valid_helper_executable(&helper_executable)? {
        return Err("The packaged menu bar helper executable is missing.".to_owned());
    }
    Ok(helper_executable)
}

fn plist_path() -> Result<PathBuf, String> {
    Ok(home_directory()?
        .join("Library/LaunchAgents")
        .join(PLIST_NAME))
}

fn home_directory() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or("The current user's home directory is unavailable.")?
        .canonicalize()
        .map_err(|error| format!("Could not resolve the current user's home directory: {error}"))
}

fn current_uid() -> Result<u32, String> {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(home_directory()?)
        .map(|metadata| metadata.uid())
        .map_err(|error| format!("Could not determine the current user's ID: {error}"))
}

fn ensure_launch_agents_directory(plist: &Path) -> Result<(), String> {
    let directory = plist
        .parent()
        .ok_or("The LaunchAgents directory is unavailable.")?;
    if !validate_launch_agents_directory(plist)? {
        fs::create_dir_all(directory)
            .map_err(|error| format!("Could not create the LaunchAgents directory: {error}"))?;
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(directory, fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("Could not secure the LaunchAgents directory: {error}"))?;
    }
    validate_launch_agents_directory(plist)?;
    Ok(())
}

fn validate_launch_agents_directory(plist: &Path) -> Result<bool, String> {
    let home = home_directory()?;
    let library = home.join("Library");
    let directory = plist
        .parent()
        .ok_or("The LaunchAgents directory is unavailable.")?;
    let library_metadata = match fs::symlink_metadata(&library) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => {
            return Err(format!(
                "Could not inspect the user's Library directory: {error}"
            ))
        }
    };
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    if library_metadata.file_type().is_symlink()
        || !library_metadata.is_dir()
        || library_metadata.uid() != current_uid()?
        || library_metadata.permissions().mode() & 0o022 != 0
    {
        return Err(
            "The user's Library path is not a safe directory owned by the current user.".to_owned(),
        );
    }
    let metadata = match fs::symlink_metadata(directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => {
            return Err(format!(
                "Could not inspect the LaunchAgents directory: {error}"
            ));
        }
    };
    if metadata.file_type().is_symlink()
        || !metadata.is_dir()
        || metadata.uid() != current_uid()?
        || metadata.permissions().mode() & 0o022 != 0
    {
        return Err(
            "The LaunchAgents path is not a safe directory owned by the current user.".to_owned(),
        );
    }
    Ok(true)
}

fn launch_plist(executable: &Path) -> Result<Vec<u8>, String> {
    let executable = executable
        .to_str()
        .ok_or("Menu bar helper path is not valid UTF-8.")?;
    if executable.chars().any(char::is_control) {
        return Err("Menu bar helper path contains unsupported control characters.".to_owned());
    }
    let executable = xml_escape(executable);
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>Label</key><string>{LABEL}</string><key>ProgramArguments</key><array><string>{executable}</string><string>--menu-bar-agent</string></array><key>RunAtLoad</key><true/><key>KeepAlive</key><true/><key>LimitLoadToSessionType</key><string>Aqua</string></dict></plist>\n"
    )
    .into_bytes())
}

fn read_plist_if_present(path: &Path) -> Result<Option<Vec<u8>>, String> {
    if !validate_launch_agents_directory(path)? {
        return Ok(None);
    }
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            if metadata.file_type().is_symlink()
                || !metadata.is_file()
                || metadata.len() > MAX_PLIST_BYTES
                || metadata.uid() != current_uid()?
                || metadata.nlink() != 1
                || metadata.permissions().mode() & 0o022 != 0
            {
                return Err("The menu bar login item is not a safe, owned plist file.".to_owned());
            }
            let bytes = fs::read(path)
                .map_err(|error| format!("Could not read the menu bar login item: {error}"))?;
            if bytes.len() as u64 > MAX_PLIST_BYTES {
                return Err("The menu bar login item exceeds 64 KiB.".to_owned());
            }
            let executable = agent_executable_from_plist(&bytes)?;
            let expected = launch_plist(&executable)?;
            if bytes != expected {
                return Err(
                    "The menu bar login item has unexpected contents; it was left untouched."
                        .to_owned(),
                );
            }
            Ok(Some(bytes))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!(
            "Could not inspect the menu bar login item: {error}"
        )),
    }
}

fn read_legacy_plist(path: &Path) -> Result<Vec<u8>, String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Could not inspect the previous menu bar login item: {error}"))?;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    if metadata.file_type().is_symlink()
        || !metadata.is_file()
        || metadata.len() > MAX_PLIST_BYTES
        || metadata.uid() != current_uid()?
        || metadata.nlink() != 1
        || metadata.permissions().mode() & 0o022 != 0
    {
        return Err("The previous menu bar login item is not a safe, owned plist file.".to_owned());
    }
    let bytes = fs::read(path)
        .map_err(|error| format!("Could not read the previous menu bar login item: {error}"))?;
    if bytes.len() as u64 > MAX_PLIST_BYTES {
        return Err("The previous menu bar login item exceeds 64 KiB.".to_owned());
    }
    Ok(bytes)
}

fn parse_legacy_plist(bytes: &[u8]) -> Result<(String, Vec<String>), String> {
    use quick_xml::events::Event;
    use quick_xml::Reader;

    let mut reader = Reader::from_reader(bytes);
    reader.config_mut().trim_text(true);
    let mut buffer = Vec::new();
    let mut current_key = None::<String>;
    let mut active_value = None::<String>;
    let mut value_text = String::new();
    let mut in_program_arguments = false;
    let mut label = None::<String>;
    let mut arguments = Vec::new();

    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(element)) if element.name().as_ref() == b"key" => {
                active_value = Some("key".to_owned());
                value_text.clear();
            }
            Ok(Event::Start(element)) if element.name().as_ref() == b"array" => {
                if current_key.as_deref() == Some("ProgramArguments") {
                    in_program_arguments = true;
                }
            }
            Ok(Event::Start(element)) if element.name().as_ref() == b"string" => {
                if in_program_arguments || current_key.as_deref() == Some("Label") {
                    active_value = Some("string".to_owned());
                    value_text.clear();
                }
            }
            Ok(Event::Text(text)) if active_value.is_some() => {
                let decoded = text
                    .decode()
                    .map_err(|_| "The previous menu bar login item contains invalid XML.")?;
                let decoded = quick_xml::escape::unescape(&decoded)
                    .map_err(|_| "The previous menu bar login item contains invalid XML.")?;
                value_text.push_str(&decoded);
            }
            Ok(Event::End(element)) if element.name().as_ref() == b"key" => {
                current_key = Some(value_text.clone());
                active_value = None;
            }
            Ok(Event::End(element)) if element.name().as_ref() == b"string" => {
                if active_value.as_deref() == Some("string") {
                    if in_program_arguments {
                        arguments.push(value_text.clone());
                    } else if current_key.as_deref() == Some("Label") {
                        if label.replace(value_text.clone()).is_some() {
                            return Err(
                                "The previous menu bar login item contains duplicate labels."
                                    .to_owned(),
                            );
                        }
                    }
                    active_value = None;
                    value_text.clear();
                }
            }
            Ok(Event::End(element)) if element.name().as_ref() == b"array" => {
                if in_program_arguments {
                    in_program_arguments = false;
                    current_key = None;
                }
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => {
                return Err("The previous menu bar login item contains invalid XML.".to_owned())
            }
        }
        buffer.clear();
    }
    let label = label.ok_or("The previous menu bar login item has no label.")?;
    if arguments.is_empty() {
        return Err("The previous menu bar login item has no program argument.".to_owned());
    }
    Ok((label, arguments))
}

fn validate_legacy_helper_bundle(executable: &Path) -> Result<(), String> {
    let metadata = match fs::symlink_metadata(executable) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("Could not inspect the previous helper: {error}")),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(
            "The previous helper executable is not a regular file; it was left untouched."
                .to_owned(),
        );
    }
    let info_path = executable
        .parent()
        .and_then(Path::parent)
        .ok_or("The previous helper bundle path is invalid.")?
        .join("Info.plist");
    let info = read_bounded_file(&info_path, MAX_PLIST_BYTES)?;
    if !plist_string_equals(&info, "CFBundleIdentifier", LEGACY_HELPER_BUNDLE_ID)? {
        return Err(
            "The previous helper bundle is not recognized; it was left untouched.".to_owned(),
        );
    }
    Ok(())
}

fn plist_string_equals(bytes: &[u8], key: &str, expected: &str) -> Result<bool, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "Info.plist is not valid UTF-8.")?;
    let marker = format!("<key>{key}</key>");
    let Some((_, value)) = text.split_once(&marker) else {
        return Ok(false);
    };
    let value = value.trim_start();
    let Some(value) = value.strip_prefix("<string>") else {
        return Ok(false);
    };
    let Some((value, _)) = value.split_once("</string>") else {
        return Ok(false);
    };
    let value =
        quick_xml::escape::unescape(value).map_err(|_| "Info.plist contains invalid XML.")?;
    Ok(value == expected)
}

fn agent_executable_from_plist(bytes: &[u8]) -> Result<PathBuf, String> {
    let text =
        std::str::from_utf8(bytes).map_err(|_| "The menu bar login item is not valid UTF-8.")?;
    let marker = "<key>ProgramArguments</key><array><string>";
    let remainder = text
        .split_once(marker)
        .map(|(_, remainder)| remainder)
        .ok_or("The menu bar login item has unexpected arguments.")?;
    let (raw_path, _) = remainder
        .split_once("</string><string>--menu-bar-agent</string></array>")
        .ok_or("The menu bar login item has unexpected arguments.")?;
    let decoded = quick_xml::escape::unescape(raw_path)
        .map_err(|_| "The menu bar login item contains invalid XML.")?;
    let executable = PathBuf::from(decoded.as_ref());
    let expected_suffix = Path::new(
        "Contents/Library/LoginItems/OSXUtilityMenuBarAgent.app/Contents/MacOS/OSXUtilityMenuBarAgent",
    );
    if !executable.is_absolute() || !executable.ends_with(expected_suffix) {
        return Err(
            "The menu bar login item points outside its expected helper bundle.".to_owned(),
        );
    }
    Ok(executable)
}

fn atomic_write(path: &Path, bytes: &[u8], replace: bool) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or("Launch item path has no parent directory.")?;
    ensure_launch_agents_directory(path)?;
    let mut temporary = NamedTempFile::new_in(parent)
        .map_err(|error| format!("Could not create a temporary login item: {error}"))?;
    temporary
        .write_all(bytes)
        .and_then(|()| temporary.as_file().sync_all())
        .map_err(|error| format!("Could not write the menu bar login item: {error}"))?;
    use std::os::unix::fs::PermissionsExt;
    temporary
        .as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|error| format!("Could not secure the menu bar login item: {error}"))?;
    let persisted = if replace {
        temporary.persist(path).map(|_| ())
    } else {
        temporary.persist_noclobber(path).map(|_| ())
    };
    persisted.map_err(|error| format!("Could not install the menu bar login item: {}", error.error))
}

fn launch_domain() -> Result<String, String> {
    Ok(format!("gui/{}", current_uid()?))
}

fn launch_target() -> Result<String, String> {
    Ok(format!("{}/{}", launch_domain()?, LABEL))
}

fn path_text(path: &Path) -> Result<String, String> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| "Launch item path is not valid UTF-8.".to_owned())
}

fn run_launchctl(arguments: &[&str]) -> Result<(std::process::ExitStatus, String), String> {
    let mut child = Command::new("/bin/launchctl")
        .args(arguments)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not run launchctl: {error}"))?;
    let deadline = Instant::now() + COMMAND_TIMEOUT;
    loop {
        match child
            .try_wait()
            .map_err(|error| format!("Could not wait for launchctl: {error}"))?
        {
            Some(status) => {
                let output = child
                    .wait_with_output()
                    .map_err(|error| format!("Could not read launchctl output: {error}"))?;
                let text = String::from_utf8_lossy(&output.stdout).to_string()
                    + &String::from_utf8_lossy(&output.stderr);
                let _ = status;
                return Ok((output.status, text));
            }
            None if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("launchctl timed out after five seconds.".to_owned());
            }
        }
    }
}

fn read_bounded_file(path: &Path, max_bytes: u64) -> Result<Vec<u8>, String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Could not inspect {}: {error}", path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > max_bytes {
        return Err(format!("{} is not a bounded regular file.", path.display()));
    }
    let bytes =
        fs::read(path).map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    if bytes.len() as u64 > max_bytes {
        return Err(format!("{} exceeds the allowed file size.", path.display()));
    }
    Ok(bytes)
}

fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::symlink_metadata(path).is_ok_and(|metadata| {
        !metadata.file_type().is_symlink()
            && metadata.is_file()
            && metadata.permissions().mode() & 0o111 != 0
    })
}

fn is_valid_helper_executable(path: &Path) -> Result<bool, String> {
    if !is_executable_file(path) {
        return Ok(false);
    }
    let Some(contents) = path.parent().and_then(Path::parent) else {
        return Ok(false);
    };
    let info = match read_bounded_file(&contents.join("Info.plist"), MAX_PLIST_BYTES) {
        Ok(info) => info,
        Err(_) => return Ok(false),
    };
    let Ok(info) = std::str::from_utf8(&info) else {
        return Ok(false);
    };
    Ok(info.contains(&format!(
        "<key>CFBundleIdentifier</key><string>{HELPER_BUNDLE_ID}</string>"
    )) && info.contains("<key>LSUIElement</key><true/>"))
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
