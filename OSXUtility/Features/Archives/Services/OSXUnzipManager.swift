import Foundation
import Combine
import MacZipCore

@MainActor
final class OSXUnzipManager: ObservableObject {
    @Published private(set) var selectedArchive: URL?
    @Published private(set) var destinationParent: URL?
    @Published private(set) var extractionDestination: URL?
    @Published private(set) var isExtracting = false
    @Published private(set) var isCompressing = false
    @Published private(set) var isRegisteringDefaultHandler = false
    @Published private(set) var isShowingError = false
    @Published private(set) var isExtractionComplete = false
    @Published private(set) var compressionResultURL: URL?
    @Published private(set) var progress: Double?
    @Published private(set) var statusMessage = ApplicationLanguage.localizedString("Choose an archive to get started.")
    @Published private(set) var resultMessage: String?
    @Published private(set) var defaultHandlerMessage: String?

    private let archiveService = OSXUnzipArchiveService()
    private let defaultHandler = OSXUnzipDefaultHandler()

    var suggestedDestination: URL? {
        guard let selectedArchive else { return nil }
        let parent = destinationParent ?? selectedArchive.deletingLastPathComponent()
        let folderName = OSXUnzipArchiveType.baseName(for: selectedArchive)
        let initial = parent.appendingPathComponent(folderName, isDirectory: true)
        guard FileManager.default.fileExists(atPath: initial.path) else { return initial }

        var suffix = 2
        while true {
            let candidate = parent.appendingPathComponent("\(folderName) \(suffix)", isDirectory: true)
            if !FileManager.default.fileExists(atPath: candidate.path) { return candidate }
            suffix += 1
        }
    }

    var displayedDestination: URL? {
        extractionDestination ?? suggestedDestination
    }

    var isSelectedArchiveSupported: Bool {
        selectedArchive.map(OSXUnzipArchiveType.supports) ?? false
    }

    var isBusy: Bool {
        isExtracting || isCompressing
    }

    func openArchive(_ url: URL) {
        guard url.isFileURL, !isBusy else { return }
        selectedArchive = url.standardizedFileURL
        destinationParent = url.deletingLastPathComponent()
        extractionDestination = nil
        compressionResultURL = nil
        resultMessage = nil
        isShowingError = false
        isExtractionComplete = false
        progress = nil
        statusMessage = ApplicationLanguage.localizedString("Ready to extract.")
        showUnsupportedArchiveMessageIfNeeded()
    }

    func chooseDestinationParent(_ url: URL) {
        guard url.isFileURL else { return }
        destinationParent = url.standardizedFileURL
        extractionDestination = nil
        compressionResultURL = nil
        resultMessage = nil
        isShowingError = false
        isExtractionComplete = false
        statusMessage = ApplicationLanguage.localizedString("Ready to extract.")
        showUnsupportedArchiveMessageIfNeeded()
    }

    func extractSelectedArchive(using portsManager: PortsManager) {
        guard !isBusy,
              !isRegisteringDefaultHandler,
              isSelectedArchiveSupported,
              let selectedArchive,
              let destination = suggestedDestination else { return }

        isExtracting = true
        isShowingError = false
        isExtractionComplete = false
        extractionDestination = destination
        compressionResultURL = nil
        resultMessage = nil
        progress = nil
        statusMessage = ApplicationLanguage.localizedString("Preparing archive extraction")

        Task {
            do {
                let output = try await portsManager.withOperationLog(
                    "Extract archive \(selectedArchive.lastPathComponent)",
                    operation: {
                        try await archiveService.extract(archive: selectedArchive, to: destination) { [weak self] fraction, message in
                            Task { @MainActor in
                                self?.progress = fraction
                                self?.statusMessage = message
                            }
                        }
                    }
                )
                extractionDestination = output
                resultMessage = String(
                    format: ApplicationLanguage.localizedString("Extraction complete: %@"),
                    output.path
                )
                statusMessage = ApplicationLanguage.localizedString("Extraction complete.")
                progress = 1
                isExtractionComplete = true
            } catch {
                resultMessage = error.localizedDescription
                statusMessage = ApplicationLanguage.localizedString("Extraction failed.")
                isShowingError = true
            }
            isExtracting = false
        }
    }

    func compressSelectedItems(
        _ inputs: [URL],
        output: URL,
        format: MacZipCore.ArchiveService.CompressFormat,
        using portsManager: PortsManager
    ) {
        guard !isBusy, !isRegisteringDefaultHandler else { return }

        var securityScopedInputs = inputs.filter { $0.startAccessingSecurityScopedResource() }
        if output.startAccessingSecurityScopedResource() {
            securityScopedInputs.append(output)
        }
        isCompressing = true
        isShowingError = false
        isExtractionComplete = false
        extractionDestination = nil
        compressionResultURL = nil
        resultMessage = nil
        progress = nil
        statusMessage = ApplicationLanguage.localizedString("Preparing archive compression")

        Task {
            defer {
                securityScopedInputs.forEach { $0.stopAccessingSecurityScopedResource() }
            }
            do {
                let output = try await portsManager.withOperationLog(
                    "Create \(format.localizedName) archive",
                    operation: {
                        try await archiveService.compress(inputs: inputs, to: output, format: format) { [weak self] fraction, message in
                            Task { @MainActor in
                                self?.progress = fraction
                                self?.statusMessage = message
                            }
                        }
                    }
                )
                compressionResultURL = output
                resultMessage = String(
                    format: ApplicationLanguage.localizedString("Compression complete: %@"),
                    output.path
                )
                statusMessage = ApplicationLanguage.localizedString("Compression complete.")
                progress = 1
            } catch {
                resultMessage = error.localizedDescription
                statusMessage = ApplicationLanguage.localizedString("Compression failed.")
                isShowingError = true
            }
            isCompressing = false
        }
    }

    func registerDefaultHandler(using portsManager: PortsManager) {
        guard !isBusy, !isRegisteringDefaultHandler else { return }
        isRegisteringDefaultHandler = true
        defaultHandlerMessage = ApplicationLanguage.localizedString("Waiting for macOS confirmation…")

        Task {
            let result = await portsManager.withOperationLog(
                "Register OSXUtility as the default archive handler",
                operation: { await defaultHandler.setAsDefaultHandler() },
                failureMessage: { result in
                    result.failures.isEmpty ? nil : result.failures.joined(separator: ", ")
                }
            )
            if result.failures.isEmpty {
                defaultHandlerMessage = ApplicationLanguage.localizedString("OSXUtility is now the default app for supported archive types.")
            } else {
                defaultHandlerMessage = String(
                    format: ApplicationLanguage.localizedString("Registered %1$d archive types. macOS did not approve: %2$@"),
                    result.registered,
                    result.failures.joined(separator: ", ")
                )
            }
            isRegisteringDefaultHandler = false
        }
    }

    private func showUnsupportedArchiveMessageIfNeeded() {
        guard selectedArchive != nil, !isSelectedArchiveSupported else { return }
        resultMessage = ApplicationLanguage.localizedString("This archive format is not supported.")
        statusMessage = ApplicationLanguage.localizedString("Unsupported archive format.")
        isShowingError = true
    }
}
