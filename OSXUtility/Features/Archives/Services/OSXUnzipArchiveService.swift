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

    func compress(
        inputs: [URL],
        to requestedOutput: URL,
        format: MacZipCore.ArchiveService.CompressFormat,
        progress: @escaping @Sendable (Double?, String) -> Void
    ) async throws -> URL {
        guard requestedOutput.isFileURL else { throw OSXUnzipArchiveError.invalidCompressionInputs }
        let reporter = OSXUnzipArchiveProgressReporter(progress: progress)
        let archive = try await Task.detached(priority: .userInitiated) {
            let normalizedInputs = try Self.normalizedCompressionInputs(inputs)
            let output = Self.outputURL(requestedOutput, for: format)
            var isDirectory: ObjCBool = false
            guard FileManager.default.fileExists(atPath: output.deletingLastPathComponent().path, isDirectory: &isDirectory),
                  isDirectory.boolValue else {
                throw OSXUnzipArchiveError.outputFolderUnavailable
            }
            guard !Self.outputIsInsideSelectedDirectory(output, inputs: normalizedInputs) else {
                throw OSXUnzipArchiveError.outputInsideInputFolder
            }

            if format == .tarGz {
                let parentDirectories = Set(
                    normalizedInputs.map { $0.deletingLastPathComponent().standardizedFileURL.path }
                        + [output.deletingLastPathComponent().standardizedFileURL.path]
                )
                guard parentDirectories.count == 1 else {
                    throw OSXUnzipArchiveError.tarGzRequiresSingleFolder
                }
            }

            if format == .sevenZip, !MacZipCore.ExternalArchiver.shared.isSevenZipAvailable {
                throw OSXUnzipArchiveError.sevenZipEngineUnavailable
            }

            return try MacZipCore.ArchiveService.shared.compress(
                inputs: normalizedInputs,
                output: output,
                format: format,
                reporter: reporter
            )
        }.value

        guard FileManager.default.fileExists(atPath: archive.path) else {
            throw OSXUnzipArchiveError.outputArchiveMissing
        }
        return archive
    }

    private static func outputURL(
        _ requestedOutput: URL,
        for format: MacZipCore.ArchiveService.CompressFormat
    ) -> URL {
        let output = requestedOutput.standardizedFileURL
        let requiredSuffix = ".\(format.fileExtension)".lowercased()
        guard !output.lastPathComponent.lowercased().hasSuffix(requiredSuffix) else { return output }
        return output.deletingLastPathComponent()
            .appendingPathComponent(output.lastPathComponent + ".\(format.fileExtension)")
    }

    private static func outputIsInsideSelectedDirectory(_ output: URL, inputs: [URL]) -> Bool {
        let resolvedOutputPath = output.deletingLastPathComponent()
            .resolvingSymlinksInPath()
            .appendingPathComponent(output.lastPathComponent)
            .standardizedFileURL.path
        return inputs.contains { input in
            var isDirectory: ObjCBool = false
            guard FileManager.default.fileExists(atPath: input.path, isDirectory: &isDirectory),
                  isDirectory.boolValue else { return false }
            let directoryPath = input.resolvingSymlinksInPath().standardizedFileURL.path
            let prefix = directoryPath.hasSuffix("/") ? directoryPath : directoryPath + "/"
            return resolvedOutputPath == directoryPath || resolvedOutputPath.hasPrefix(prefix)
        }
    }

    private static func normalizedCompressionInputs(_ inputs: [URL]) throws -> [URL] {
        guard !inputs.isEmpty else { throw OSXUnzipArchiveError.invalidCompressionInputs }
        let fileManager = FileManager.default
        var seenPaths = Set<String>()
        var uniqueInputs: [(url: URL, isDirectory: Bool)] = []
        for input in inputs {
            guard input.isFileURL else { throw OSXUnzipArchiveError.invalidCompressionInputs }
            let standardized = input.standardizedFileURL
            var isDirectory: ObjCBool = false
            guard fileManager.fileExists(atPath: standardized.path, isDirectory: &isDirectory) else {
                throw OSXUnzipArchiveError.invalidCompressionInputs
            }
            guard seenPaths.insert(standardized.path).inserted else { continue }
            uniqueInputs.append((standardized, isDirectory.boolValue))
        }
        guard !uniqueInputs.isEmpty else { throw OSXUnzipArchiveError.invalidCompressionInputs }

        let shallowestFirst = uniqueInputs.sorted { $0.url.pathComponents.count < $1.url.pathComponents.count }
        var normalized: [(url: URL, isDirectory: Bool)] = []
        for input in shallowestFirst {
            let isCoveredBySelectedDirectory = normalized.contains { parent in
                guard parent.isDirectory else { return false }
                let parentPath = parent.url.path.hasSuffix("/") ? parent.url.path : parent.url.path + "/"
                return input.url.path.hasPrefix(parentPath)
            }
            if !isCoveredBySelectedDirectory { normalized.append(input) }
        }
        return normalized.map { $0.url }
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
    case invalidCompressionInputs
    case outputFolderUnavailable
    case outputInsideInputFolder
    case tarGzRequiresSingleFolder
    case outputArchiveMissing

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
        case .invalidCompressionInputs:
            ApplicationLanguage.localizedString("Choose at least one existing file or folder to archive.")
        case .outputFolderUnavailable:
            ApplicationLanguage.localizedString("The selected output folder is no longer available.")
        case .outputInsideInputFolder:
            ApplicationLanguage.localizedString("Choose an output location outside the selected folders.")
        case .tarGzRequiresSingleFolder:
            ApplicationLanguage.localizedString("TAR.GZ output and selected items must be in the same folder.")
        case .outputArchiveMissing:
            ApplicationLanguage.localizedString("The archive file was not created.")
        }
    }
}
