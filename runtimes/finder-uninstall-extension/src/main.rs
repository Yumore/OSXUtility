#[cfg(target_os = "macos")]
mod macos {

    use objc2::rc::{Allocated, Retained};
    use objc2::{define_class, msg_send, sel, ClassType, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSMenu, NSMenuItem, NSWorkspace};
    use objc2_finder_sync::{
        FIFinderSync, FIFinderSyncController, FIFinderSyncProtocol, FIMenuKind,
    };
    use objc2_foundation::{NSLocale, NSObject, NSObjectProtocol, NSSet, NSString, NSURL};
    use std::collections::BTreeSet;
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::path::PathBuf;

    const MAX_APPLICATIONS_PER_REQUEST: usize = 32;
    const URL_SCHEME: &str = "osxutility";
    const URL_HOST: &str = "uninstall";

    define_class!(
        #[unsafe(super(FIFinderSync))]
        #[name = "OSXUtilityFinderUninstallExtension"]
        #[thread_kind = MainThreadOnly]
        #[ivars = ()]
        struct FinderUninstallExtension;

        impl FinderUninstallExtension {
            #[unsafe(method_id(init))]
            fn init(this: Allocated<Self>) -> Retained<Self> {
                let this = this.set_ivars(());
                let this = unsafe { msg_send![super(this), init] };
                observe_application_roots();
                this
            }

            #[unsafe(method_id(menuForMenuKind:))]
            fn menu_for_menu_kind(&self, menu_kind: FIMenuKind) -> Option<Retained<NSMenu>> {
                (|| {
                    if menu_kind != FIMenuKind::ContextualMenuForItems {
                        return None;
                    }
                    let marker = MainThreadMarker::new()?;
                    let paths = selected_application_paths()?;
                    if paths.is_empty() {
                        return None;
                    }

                    let title = finder_menu_title(paths.len());
                    let menu =
                        NSMenu::initWithTitle(NSMenu::alloc(marker), &NSString::from_str("OSXUtility"));
                    let item = unsafe {
                        NSMenuItem::initWithTitle_action_keyEquivalent(
                            NSMenuItem::alloc(marker),
                            &NSString::from_str(title),
                            Some(sel!(uninstallSelectedApplications:)),
                            &NSString::from_str(""),
                        )
                    };
                    unsafe { item.setTarget(Some(self)) };
                    if paths.len() > MAX_APPLICATIONS_PER_REQUEST {
                        item.setEnabled(false);
                    }
                    menu.addItem(&item);
                    Some(menu)
                })()
            }

            #[unsafe(method(uninstallSelectedApplications:))]
            fn uninstall_selected_applications(&self, _sender: &NSObject) {
                let Some(paths) = selected_application_paths() else {
                    return;
                };
                if paths.len() > MAX_APPLICATIONS_PER_REQUEST {
                    return;
                }
                let Some(url) = uninstall_url(&paths) else {
                    return;
                };
                if !NSWorkspace::sharedWorkspace().openURL(&url) {
                    eprintln!("Finder Sync could not open the OSXUtility uninstall URL.");
                }
            }
        }

        unsafe impl NSObjectProtocol for FinderUninstallExtension {}
        unsafe impl FIFinderSyncProtocol for FinderUninstallExtension {}
    );

    extern "C" fn register_finder_uninstall_extension() {
        let _ = FinderUninstallExtension::class();
    }

    #[used]
    #[unsafe(link_section = "__DATA,__mod_init_func")]
    static REGISTER_FINDER_UNINSTALL_EXTENSION: extern "C" fn() =
        register_finder_uninstall_extension;

    fn observe_application_roots() {
        let roots = application_roots();
        let urls = roots
            .iter()
            .map(|path| {
                NSURL::fileURLWithPath_isDirectory(
                    &NSString::from_str(&path.to_string_lossy()),
                    true,
                )
            })
            .collect::<Vec<_>>();
        let url_set = NSSet::from_retained_slice(&urls);
        // SAFETY: Finder Sync calls the extension initializer on its main thread.
        let controller = unsafe { FIFinderSyncController::defaultController() };
        // SAFETY: The set contains file URLs for the roots this extension manages.
        unsafe { controller.setDirectoryURLs(Some(&url_set)) };
    }

    fn selected_application_paths() -> Option<Vec<PathBuf>> {
        // SAFETY: Finder Sync only exposes the selection while this method runs from
        // menuForMenuKind: or an action created by that menu.
        let controller = unsafe { FIFinderSyncController::defaultController() };
        // SAFETY: This function is called only from the two permitted menu callbacks.
        let selected = unsafe { controller.selectedItemURLs() }?;
        let roots = application_roots();
        let mut paths = BTreeSet::new();
        for url in selected {
            let Some(path) = selected_application_path(&url, &roots) else {
                continue;
            };
            paths.insert(path);
            if paths.len() > MAX_APPLICATIONS_PER_REQUEST {
                break;
            }
        }
        Some(paths.into_iter().collect())
    }

    fn selected_application_path(url: &NSURL, roots: &[PathBuf]) -> Option<PathBuf> {
        if !url.isFileURL() {
            return None;
        }
        let url = url.standardizedURL()?;
        let path = PathBuf::from(url.path()?.to_string());
        let extension = path.extension()?.to_str()?;
        if !extension.eq_ignore_ascii_case("app") {
            return None;
        }
        let parent = path.parent()?;
        roots.iter().any(|root| root == parent).then_some(path)
    }

    fn application_roots() -> Vec<PathBuf> {
        let mut roots = vec![PathBuf::from("/Applications")];
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            if home.is_absolute() {
                roots.push(home.join("Applications"));
            }
        }
        roots
    }

    fn finder_menu_title(application_count: usize) -> &'static str {
        let locale = NSLocale::currentLocale().localeIdentifier().to_string();
        let locale = locale.to_ascii_lowercase();
        let is_traditional_chinese = locale.contains("hant")
            || locale.contains("zh_tw")
            || locale.contains("zh_hk")
            || locale.contains("zh_mo");
        let is_simplified_chinese = locale.starts_with("zh");
        if is_traditional_chinese {
            if application_count > MAX_APPLICATIONS_PER_REQUEST {
                "請選取 32 個或以下的應用程式。"
            } else if application_count == 1 {
                "使用 OSXUtility 解除安裝…"
            } else {
                "使用 OSXUtility 解除安裝所選應用程式…"
            }
        } else if is_simplified_chinese {
            if application_count > MAX_APPLICATIONS_PER_REQUEST {
                "请选择不超过 32 个应用。"
            } else if application_count == 1 {
                "使用 OSXUtility 卸载…"
            } else {
                "使用 OSXUtility 卸载所选应用…"
            }
        } else if application_count > MAX_APPLICATIONS_PER_REQUEST {
            "Select 32 or fewer applications for OSXUtility…"
        } else if application_count == 1 {
            "Uninstall with OSXUtility…"
        } else {
            "Uninstall Selected Apps with OSXUtility…"
        }
    }

    fn uninstall_url(paths: &[PathBuf]) -> Option<Retained<NSURL>> {
        if paths.is_empty() || paths.len() > MAX_APPLICATIONS_PER_REQUEST {
            return None;
        }
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        for path in paths {
            query.append_pair("path", &path.to_string_lossy());
        }
        let value = format!("{URL_SCHEME}://{URL_HOST}?{}", query.finish());
        NSURL::URLWithString(&NSString::from_str(&value))
    }

    #[link(name = "Foundation", kind = "framework")]
    unsafe extern "C" {
        fn NSExtensionMain(argc: i32, argv: *const *const std::ffi::c_char) -> i32;
    }

    pub fn run() {
        let arguments = std::env::args_os()
            .map(|argument| {
                CString::new(argument.as_os_str().as_bytes())
                    .expect("process arguments cannot contain NUL bytes")
            })
            .collect::<Vec<_>>();
        let mut argument_pointers = arguments
            .iter()
            .map(|argument| argument.as_ptr())
            .collect::<Vec<_>>();
        argument_pointers.push(std::ptr::null());
        let argument_count = i32::try_from(arguments.len()).unwrap_or(i32::MAX);
        // SAFETY: The argument buffers outlive the call and are NUL-terminated by CString.
        let status = unsafe { NSExtensionMain(argument_count, argument_pointers.as_ptr()) };
        std::process::exit(status);
    }
}

#[cfg(target_os = "macos")]
fn main() {
    macos::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("The Finder Sync extension can only run on macOS.");
    std::process::exit(1);
}
