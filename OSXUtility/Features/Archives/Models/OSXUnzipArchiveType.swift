import Foundation
import UniformTypeIdentifiers

enum OSXUnzipArchiveType: CaseIterable, Identifiable {
    case zip
    case jar
    case sevenZip
    case rar
    case tar
    case gzip
    case tarGzip
    case bzip2
    case tarBzip2
    case xz
    case tarXz
    case zstd
    case tarZstd
    case lzip
    case lz4
    case brotli
    case lrzip
    case snappy
    case zipx
    case appleArchive
    case wim
    case iso

    var id: String { identifier }

    var title: String {
        switch self {
        case .zip: "ZIP"
        case .jar: "JAR"
        case .sevenZip: "7Z"
        case .rar: "RAR"
        case .tar: "TAR"
        case .gzip: "GZIP"
        case .tarGzip: "TAR.GZ"
        case .bzip2: "BZIP2"
        case .tarBzip2: "TAR.BZ2"
        case .xz: "XZ"
        case .tarXz: "TAR.XZ"
        case .zstd: "Zstandard"
        case .tarZstd: "TAR.ZST"
        case .lzip: "LZIP"
        case .lz4: "LZ4"
        case .brotli: "Brotli"
        case .lrzip: "LRZIP"
        case .snappy: "Snappy"
        case .zipx: "ZIPX"
        case .appleArchive: "Apple Archive"
        case .wim: "WIM"
        case .iso: "ISO"
        }
    }

    var identifier: String {
        switch self {
        case .zip: "public.zip-archive"
        case .jar: "com.sun.java-archive"
        case .sevenZip: "org.7-zip.7-zip-archive"
        case .rar: "com.rarlab.rar-archive"
        case .tar: "public.tar-archive"
        case .gzip: "org.gnu.gnu-zip-archive"
        case .tarGzip: "org.gnu.gnu-zip-tar-archive"
        case .bzip2: "public.bzip2-archive"
        case .tarBzip2: "public.tar-bzip2-archive"
        case .xz: "org.tukaani.xz-archive"
        case .tarXz: "org.tukaani.tar-xz-archive"
        case .zstd: "com.yumore.osxutility.archive.zstd"
        case .tarZstd: "com.yumore.osxutility.archive.tar-zstd"
        case .lzip: "com.yumore.osxutility.archive.lzip"
        case .lz4: "com.yumore.osxutility.archive.lz4"
        case .brotli: "com.yumore.osxutility.archive.brotli"
        case .lrzip: "com.yumore.osxutility.archive.lrzip"
        case .snappy: "com.yumore.osxutility.archive.snappy"
        case .zipx: "com.yumore.osxutility.archive.zipx"
        case .appleArchive: "com.apple.archive"
        case .wim: "com.yumore.osxutility.archive.wim"
        case .iso: "public.iso-image"
        }
    }

    var extensions: [String] {
        switch self {
        case .zip: ["zip"]
        case .jar: ["jar"]
        case .sevenZip: ["7z"]
        case .rar: ["rar"]
        case .tar: ["tar"]
        case .gzip: ["gz", "gzip"]
        case .tarGzip: ["tgz", "tar.gz"]
        case .bzip2: ["bz2", "bzip2"]
        case .tarBzip2: ["tbz", "tbz2", "tar.bz2"]
        case .xz: ["xz"]
        case .tarXz: ["txz", "tar.xz"]
        case .zstd: ["zst", "zstd"]
        case .tarZstd: ["tzst", "tar.zst", "tar.zstd"]
        case .lzip: ["lz", "lzip"]
        case .lz4: ["lz4"]
        case .brotli: ["br", "brotli"]
        case .lrzip: ["lrz", "lrzip"]
        case .snappy: ["sz", "snappy"]
        case .zipx: ["zipx"]
        case .appleArchive: ["aar"]
        case .wim: ["wim"]
        case .iso: ["iso"]
        }
    }

    var uniformType: UTType? { UTType(identifier) }

    static let defaultTypes: [OSXUnzipArchiveType] = [
        .zip, .jar, .sevenZip, .rar, .tar, .gzip, .tarGzip, .bzip2, .tarBzip2, .xz, .tarXz,
        .zstd, .tarZstd, .lzip, .lz4, .brotli, .lrzip, .snappy, .zipx,
        .appleArchive, .wim
    ]

    static func baseName(for archive: URL) -> String {
        let name = archive.lastPathComponent
        let lowercasedName = name.lowercased()
        let compoundExtensions = allCases
            .flatMap(\.extensions)
            .filter { $0.contains(".") }
            .sorted { $0.count > $1.count }

        if let suffix = compoundExtensions.first(where: { lowercasedName.hasSuffix(".\($0)") }) {
            let baseName = String(name.dropLast(suffix.count + 1))
            if !baseName.isEmpty { return baseName }
        }

        let baseName = archive.deletingPathExtension().lastPathComponent
        return baseName.isEmpty ? "Archive" : baseName
    }

    static func supports(_ archive: URL) -> Bool {
        let name = archive.lastPathComponent.lowercased()
        return allCases.contains { archiveType in
            archiveType.extensions.contains { suffix in
                name == suffix || name.hasSuffix(".\(suffix)")
            }
        }
    }
}
