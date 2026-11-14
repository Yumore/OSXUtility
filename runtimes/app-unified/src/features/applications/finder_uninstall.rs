use objc2_app_kit_legacy::{NSApplication, NSApplicationDelegate, NSApplicationDelegateReply};
use objc2_finder_sync::FIFinderSyncController;
use objc2_foundation_legacy::{
    MainThreadMarker, NSArray, NSNotification, NSObject, NSObjectProtocol, NSString, NSURL,
};
use objc2_legacy::rc::Retained;
use objc2_legacy::runtime::{Bool, ProtocolObject};
use objc2_legacy::{declare_class, msg_send_id, mutability, ClassType, DeclaredClass};
use std::collections::BTreeSet;
use std::path::{Component, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

const MAX_PATHS_PER_REQUEST: usize = 32;
const MAX_QUEUED_PATHS: usize = 64;
const MAX_QUEUED_ARCHIVE_PATHS: usize = 16;
const MAX_URLS_PER_EVENT: usize = 16;

static REQUESTED_APPLICATION_PATHS: OnceLock<Mutex<Vec<PathBuf>>> = OnceLock::new();
static REQUESTED_ARCHIVE_PATHS: OnceLock<Mutex<Vec<PathBuf>>> = OnceLock::new();
static ARCHIVE_OPEN_REQUEST_PENDING: AtomicBool = AtomicBool::new(false);

declare_class!(
    pub(super) struct FinderApplicationDelegate;

    unsafe impl ClassType for FinderApplicationDelegate {
        type Super = NSObject;
        type Mutability = mutability::MainThreadOnly;
        const NAME: &'static str = "OSXUtilityFinderApplicationDelegate";
    }

    impl DeclaredClass for FinderApplicationDelegate {
        type Ivars = Retained<ProtocolObject<dyn NSApplicationDelegate>>;
    }

    unsafe impl NSObjectProtocol for FinderApplicationDelegate {}

    unsafe impl NSApplicationDelegate for FinderApplicationDelegate {
        #[method(applicationDidFinishLaunching:)]
        fn application_did_finish_launching(&self, notification: &NSNotification) {
            // SAFETY: This is the system launch notification forwarded to the
            // exact delegate returned by NSApplication before replacement.
            unsafe {
                self.ivars()
                    .applicationDidFinishLaunching(notification);
            }
        }

        #[method(applicationWillTerminate:)]
        fn application_will_terminate(&self, notification: &NSNotification) {
            // SAFETY: This is the system termination notification forwarded to
            // the exact delegate returned by NSApplication before replacement.
            unsafe {
                self.ivars()
                    .applicationWillTerminate(notification);
            }
        }

        #[method(application:openURLs:)]
        fn application_open_urls(&self, application: &NSApplication, urls: &NSArray<NSURL>) {
            let mut requested = BTreeSet::new();
            let mut requested_archives = Vec::new();
            for url in urls.iter().take(MAX_URLS_PER_EVENT) {
                // SAFETY: AppKit supplies a valid NSURL instance in this callback.
                let Some(text) = (unsafe { url.absoluteString() })
                    .map(|value| value.to_string())
                else {
                    continue;
                };
                if let Some(paths) = parse_uninstall_request(&text) {
                    requested.extend(paths);
                } else if let Some(path) = archive_path_from_url(&text) {
                    requested_archives.push(path);
                }
            }

            let mut accepted = false;
            if !requested.is_empty() {
                let queue = REQUESTED_APPLICATION_PATHS.get_or_init(|| Mutex::new(Vec::new()));
                let mut queue = queue.lock().unwrap_or_else(|error| error.into_inner());
                for path in requested {
                    if queue.len() >= MAX_QUEUED_PATHS {
                        break;
                    }
                    if !queue.contains(&path) {
                        queue.push(path);
                        accepted = true;
                    }
                }
            }
            if !requested_archives.is_empty() {
                accepted |= enqueue_archive_paths(requested_archives.into_iter());
            }
            if accepted {
                #[allow(deprecated)]
                application.activateIgnoringOtherApps(true);
            }
        }

        #[method(application:openFile:)]
        fn application_open_file(&self, sender: &NSApplication, filename: &NSString) -> Bool {
            let path = PathBuf::from(filename.to_string());
            if !crate::archives::supports_archive_path(&path) {
                return Bool::NO;
            }
            let accepted = enqueue_archive_paths(std::iter::once(path));
            if accepted {
                #[allow(deprecated)]
                sender.activateIgnoringOtherApps(true);
            }
            Bool::new(accepted)
        }

        #[method(application:openFiles:)]
        fn application_open_files(&self, sender: &NSApplication, filenames: &NSArray<NSString>) {
            let paths = filenames
                .iter()
                .take(MAX_QUEUED_ARCHIVE_PATHS + 1)
                .map(|filename| PathBuf::from(filename.to_string()))
                .collect::<Vec<_>>();
            let accepted = !paths.is_empty()
                && paths.len() <= MAX_QUEUED_ARCHIVE_PATHS
                && paths
                    .iter()
                    .all(|path| crate::archives::supports_archive_path(path))
                && enqueue_archive_paths(paths.into_iter());
            // SAFETY: AppKit requires an explicit reply after `openFiles:`.
            unsafe {
                sender.replyToOpenOrPrint(if accepted {
                    NSApplicationDelegateReply::Success
                } else {
                    NSApplicationDelegateReply::Failure
                });
            }
            if accepted {
                #[allow(deprecated)]
                sender.activateIgnoringOtherApps(true);
            }
        }
    }
);

impl FinderApplicationDelegate {
    fn new(
        marker: MainThreadMarker,
        winit_delegate: Retained<ProtocolObject<dyn NSApplicationDelegate>>,
    ) -> Retained<Self> {
        let this = marker.alloc().set_ivars(winit_delegate);
        unsafe { msg_send_id![super(this), init] }
    }
}

pub(super) fn open_extension_management_interface() {
    // SAFETY: This action is triggered from the AppKit-backed UI event thread.
    unsafe { FIFinderSyncController::showExtensionManagementInterface() };
}

pub(super) fn install_application_delegate() -> Result<Retained<FinderApplicationDelegate>, String>
{
    let marker = MainThreadMarker::new()
        .ok_or_else(|| "The Finder URL handler must be installed on the main thread.".to_owned())?;
    let application = NSApplication::sharedApplication(marker);
    // SAFETY: The event loop has installed its AppKit delegate on this process.
    let winit_delegate = unsafe { application.delegate() }
        .ok_or_else(|| "winit did not install its macOS application delegate.".to_owned())?;
    let delegate = FinderApplicationDelegate::new(marker, winit_delegate);
    application.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    Ok(delegate)
}

pub(super) fn take_application_paths() -> Vec<PathBuf> {
    let Some(queue) = REQUESTED_APPLICATION_PATHS.get() else {
        return Vec::new();
    };
    let mut queue = queue.lock().unwrap_or_else(|error| error.into_inner());
    std::mem::take(&mut *queue)
}

pub(super) fn take_next_archive_path() -> Option<PathBuf> {
    let queue = REQUESTED_ARCHIVE_PATHS.get()?;
    let mut queue = queue.lock().unwrap_or_else(|error| error.into_inner());
    if queue.is_empty() {
        None
    } else {
        Some(queue.remove(0))
    }
}

pub(crate) fn pending_archive_paths_count() -> usize {
    let Some(queue) = REQUESTED_ARCHIVE_PATHS.get() else {
        return 0;
    };
    let queue = queue.lock().unwrap_or_else(|error| error.into_inner());
    queue.len()
}

pub(super) fn take_archive_open_request() -> bool {
    ARCHIVE_OPEN_REQUEST_PENDING.swap(false, Ordering::AcqRel)
}

fn enqueue_archive_paths(paths: impl IntoIterator<Item = PathBuf>) -> bool {
    let mut requested = Vec::new();
    for path in paths {
        if crate::archives::supports_archive_path(&path) && !requested.contains(&path) {
            requested.push(path);
        }
    }
    if requested.is_empty() {
        return false;
    }
    let queue = REQUESTED_ARCHIVE_PATHS.get_or_init(|| Mutex::new(Vec::new()));
    let mut queue = queue.lock().unwrap_or_else(|error| error.into_inner());
    let new_paths = requested
        .into_iter()
        .filter(|path| !queue.contains(path))
        .collect::<Vec<_>>();
    if queue.len().saturating_add(new_paths.len()) > MAX_QUEUED_ARCHIVE_PATHS {
        return false;
    }
    queue.extend(new_paths);
    ARCHIVE_OPEN_REQUEST_PENDING.store(true, Ordering::Release);
    true
}

fn archive_path_from_url(value: &str) -> Option<PathBuf> {
    if value.len() > 32_768 {
        return None;
    }
    let url = url::Url::parse(value).ok()?;
    if url.scheme() != "file"
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let path = url.to_file_path().ok()?;
    crate::archives::supports_archive_path(&path).then_some(path)
}

fn parse_uninstall_request(value: &str) -> Option<Vec<PathBuf>> {
    if value.len() > 32_768 {
        return None;
    }
    let url = url::Url::parse(value).ok()?;
    if url.scheme() != "osxutility"
        || url.host_str() != Some("uninstall")
        || !url.path().is_empty()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }

    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())?
        .canonicalize()
        .ok()?;
    let user_applications = home.join("Applications");
    let roots = [PathBuf::from("/Applications"), user_applications];
    let mut paths = BTreeSet::new();
    let mut item_count = 0;
    for (key, value) in url.query_pairs() {
        item_count += 1;
        if item_count > MAX_PATHS_PER_REQUEST || key != "path" {
            return None;
        }
        let Some(path) = validate_application_path(&value, &roots) else {
            continue;
        };
        paths.insert(path);
    }
    (!paths.is_empty()).then(|| paths.into_iter().collect())
}

fn validate_application_path(value: &str, roots: &[PathBuf]) -> Option<PathBuf> {
    let path = PathBuf::from(value);
    if !path.is_absolute()
        || !path
            .components()
            .all(|component| matches!(component, Component::RootDir | Component::Normal(_)))
        || path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_none_or(|extension| !extension.eq_ignore_ascii_case("app"))
    {
        return None;
    }
    let metadata = std::fs::symlink_metadata(&path).ok()?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return None;
    }
    let canonical = path.canonicalize().ok()?;
    let parent = canonical.parent()?;
    roots
        .iter()
        .any(|root| {
            root.canonicalize()
                .ok()
                .is_some_and(|canonical_root| canonical_root == parent)
        })
        .then_some(canonical)
}
