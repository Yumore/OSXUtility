import Foundation
import LiteZipCore
import MacZipCore

struct OSXUnzipArchiveService {
    private static let maximumExtractedBytes: Int64 = 100 * 1_024 * 1_024 * 1_024
    private static let maximumMacZipExtractedBytes: UInt64 = 100 * 1_024 * 1_024 * 1_024

    func extract(
        archive: URL,
        to destination: URL,
        progress: @escaping @Sendable (Double?, String) -> Void
    ) async throws -> URL {
        guard archive.isFileURL,
              FileManager.default.fileExists(atPath: archive.path),
              OSXUnzipArchiveType.supports(archive) else {
            throw OSXUnzipArchiveError.unsupportedArchive
        }

        let output: URL
        if shouldUseMacZip(for: archive) {
            if ["zip", "jar"].contains(archive.pathExtension.lowercased()) {
                try Self.validateMacZipExpansionSize(archive)
            }
            progress(nil, ApplicationLanguage.localizedString("Preparing archive extraction"))
            output = try await Task.detached(priority: .userInitiated) {
                try MacZipCore.ArchiveService.shared.extract(
                    archive: archive,
                    destination: destination,
                    password: nil,
                    preferPasswordBook: false,
                    conflictPolicy: .rename,
                    reporter: MacZipCore.NullProgressReporter()
                )
            }.value
        } else {
            let detectedFormat = LiteZipCore.ArchiveFormat.detect(archive)
            // LiteZipCore requires an engine URL, though its .aar path uses AppleArchive directly.
            let engineURL = Self.findSevenZipEngine()
                ?? (detectedFormat == .aar ? URL(fileURLWithPath: "/usr/bin/tar") : nil)
            guard let engineURL else {
                throw OSXUnzipArchiveError.sevenZipEngineUnavailable
            }

            let service = LiteZipCore.ArchiveService(
                engineURL: engineURL,
                maximumExtractedBytes: Self.maximumExtractedBytes
            )
            output = try await service.extract(archive: archive, destination: destination) { report in
                progress(report.fraction, report.currentFile.isEmpty
                    ? ApplicationLanguage.localizedString("Extracting archive")
                    : report.currentFile)
            }
        }

        var isDirectory: ObjCBool = false
        guard FileManager.default.fileExists(atPath: output.path, isDirectory: &isDirectory),
              isDirectory.boolValue else {
            throw OSXUnzipArchiveError.outputDirectoryMissing
        }
        return output
    }

    private func shouldUseMacZip(for archive: URL) -> Bool {
        let extensionName = archive.pathExtension.lowercased()
        return ["zip", "jar", "tar", "gz", "tgz", "bz2", "tbz", "tbz2", "xz", "txz"]
            .contains(extensionName)
            && MacZipCore.ArchiveFormat.detect(url: archive) != nil
    }

    private static func validateMacZipExpansionSize(_ archive: URL) throws {
        let entries = try MacZipCore.ZipReader(archiveURL: archive).listEntries()
        var totalBytes: UInt64 = 0
        for entry in entries {
            let addition = totalBytes.addingReportingOverflow(entry.uncompressedSize)
            guard !addition.overflow, addition.partialValue <= maximumMacZipExtractedBytes else {
                throw OSXUnzipArchiveError.archiveTooLarge
            }
            totalBytes = addition.partialValue
        }
    }

    private static func findSevenZipEngine() -> URL? {
        let candidates = [
            "/opt/local/bin/7zz",
            "/opt/homebrew/bin/7zz",
            "/usr/local/bin/7zz",
            "/opt/local/bin/7z",
            "/opt/homebrew/bin/7z",
            "/usr/local/bin/7z"
        ]
        return candidates
            .map(URL.init(fileURLWithPath:))
            .first { FileManager.default.isExecutableFile(atPath: $0.path) }
    }
}

enum OSXUnzipArchiveError: LocalizedError {
    case unsupportedArchive
    case archiveTooLarge
    case sevenZipEngineUnavailable
    case outputDirectoryMissing

    var errorDescription: String? {
        switch self {
        case .unsupportedArchive:
            ApplicationLanguage.localizedString("This archive format is not supported.")
        case .archiveTooLarge:
            ApplicationLanguage.localizedString("The archive expands beyond the 100 GB safety limit.")
        case .sevenZipEngineUnavailable:
            ApplicationLanguage.localizedString("7-Zip is needed for this format. Install 7zz with MacPorts or Homebrew, then try again.")
        case .outputDirectoryMissing:
            ApplicationLanguage.localizedString("The extraction folder was not created.")
        }
    }
}
