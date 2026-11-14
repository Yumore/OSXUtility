use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSBundle, NSError, NSString};
use objc2_uniform_type_identifiers::UTType;
use std::sync::mpsc::{self, Receiver};

#[derive(Clone, Copy)]
pub(crate) struct ArchiveType {
    pub(crate) label: &'static str,
    pub(crate) identifier: &'static str,
}

pub(crate) enum DefaultHandlerError {
    MainThreadUnavailable,
    UnknownContentType,
}

pub(crate) const ARCHIVE_TYPES: &[ArchiveType] = &[
    ArchiveType {
        label: "ZIP",
        identifier: "public.zip-archive",
    },
    ArchiveType {
        label: "ZIPX",
        identifier: "com.yumore.osxutility.archive.zipx",
    },
    ArchiveType {
        label: "JAR",
        identifier: "com.sun.java-archive",
    },
    ArchiveType {
        label: "7Z",
        identifier: "org.7-zip.7-zip-archive",
    },
    ArchiveType {
        label: "RAR",
        identifier: "com.rarlab.rar-archive",
    },
    ArchiveType {
        label: "WIM / ESD",
        identifier: "com.yumore.osxutility.archive.wim",
    },
    ArchiveType {
        label: "Apple Archive",
        identifier: "com.apple.archive",
    },
    ArchiveType {
        label: "TAR",
        identifier: "public.tar-archive",
    },
    ArchiveType {
        label: "GZIP",
        identifier: "org.gnu.gnu-zip-archive",
    },
    ArchiveType {
        label: "TAR.GZ",
        identifier: "org.gnu.gnu-zip-tar-archive",
    },
    ArchiveType {
        label: "BZIP2",
        identifier: "public.bzip2-archive",
    },
    ArchiveType {
        label: "TAR.BZ2",
        identifier: "public.tar-bzip2-archive",
    },
    ArchiveType {
        label: "XZ",
        identifier: "org.tukaani.xz-archive",
    },
    ArchiveType {
        label: "TAR.XZ",
        identifier: "org.tukaani.tar-xz-archive",
    },
    ArchiveType {
        label: "Zstandard",
        identifier: "com.yumore.osxutility.archive.zstd",
    },
    ArchiveType {
        label: "TAR.ZST",
        identifier: "com.yumore.osxutility.archive.tar-zstd",
    },
    ArchiveType {
        label: "LZIP",
        identifier: "com.yumore.osxutility.archive.lzip",
    },
    ArchiveType {
        label: "LZ4",
        identifier: "com.yumore.osxutility.archive.lz4",
    },
    ArchiveType {
        label: "Brotli",
        identifier: "com.yumore.osxutility.archive.brotli",
    },
    ArchiveType {
        label: "TAR.BR",
        identifier: "com.yumore.osxutility.archive.tar-brotli",
    },
    ArchiveType {
        label: "Snappy",
        identifier: "com.yumore.osxutility.archive.snappy",
    },
    ArchiveType {
        label: "TAR.SZ",
        identifier: "com.yumore.osxutility.archive.tar-snappy",
    },
];

/// Requests the macOS default-handler confirmation for one archive content type.
/// This must be called from the app's main thread; AppKit reports completion asynchronously.
pub(crate) fn request_default_handler(
    identifier: &str,
) -> Result<Option<Receiver<bool>>, DefaultHandlerError> {
    let _main_thread = MainThreadMarker::new().ok_or(DefaultHandlerError::MainThreadUnavailable)?;
    let identifier = NSString::from_str(identifier);
    let content_type =
        UTType::typeWithIdentifier(&identifier).ok_or(DefaultHandlerError::UnknownContentType)?;
    let workspace = NSWorkspace::sharedWorkspace();
    let application_url = NSBundle::mainBundle().bundleURL();

    if let Some(current_url) = workspace.URLForApplicationToOpenContentType(&content_type) {
        let current_path = current_url.standardizedURL().and_then(|url| url.path());
        let application_path = application_url.standardizedURL().and_then(|url| url.path());
        if current_path
            .zip(application_path)
            .is_some_and(|(current, application)| current.isEqualToString(&application))
        {
            return Ok(None);
        }
    }

    let (sender, receiver) = mpsc::channel();
    let completion = RcBlock::new(move |error: *mut NSError| {
        let _ = sender.send(error.is_null());
    });
    workspace.setDefaultApplicationAtURL_toOpenContentType_completionHandler(
        &application_url,
        &content_type,
        Some(&completion),
    );
    Ok(Some(receiver))
}
