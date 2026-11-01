import Foundation
import Combine

@MainActor
final class OSXUnzipManager: ObservableObject {
    @Published private(set) var selectedArchive: URL?
    @Published private(set) var destinationParent: URL?
    @Published private(set) var extractionDestination: URL?
    @Published private(set) var isExtracting = false
    @Published private(set) var isRegisteringDefaultHandler = false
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

    func openArchive(_ url: URL) {
        guard url.isFileURL else { return }
        selectedArchive = url.standardizedFileURL
        destinationParent = url.deletingLastPathComponent()
        extractionDestination = nil
        resultMessage = nil
        progress = nil
        statusMessage = ApplicationLanguage.localizedString("Ready to extract.")
    }

    func chooseDestinationParent(_ url: URL) {
        guard url.isFileURL else { return }
        destinationParent = url.standardizedFileURL
        extractionDestination = nil
        resultMessage = nil
        statusMessage = ApplicationLanguage.localizedString("Ready to extract.")
    }

    func extractSelectedArchive() {
        guard !isExtracting,
              let selectedArchive,
              let destination = suggestedDestination else { return }

        isExtracting = true
        extractionDestination = destination
        resultMessage = nil
        progress = nil
        statusMessage = ApplicationLanguage.localizedString("Preparing archive extraction")

        Task {
            do {
                let output = try await archiveService.extract(archive: selectedArchive, to: destination) { [weak self] fraction, message in
                    Task { @MainActor in
                        self?.progress = fraction
                        self?.statusMessage = message
                    }
                }
                extractionDestination = output
                resultMessage = String(
                    format: ApplicationLanguage.localizedString("Extraction complete: %@"),
                    output.path
                )
                statusMessage = ApplicationLanguage.localizedString("Extraction complete.")
                progress = 1
            } catch {
                resultMessage = error.localizedDescription
                statusMessage = ApplicationLanguage.localizedString("Extraction failed.")
            }
            isExtracting = false
        }
    }

    func registerDefaultHandler() {
        guard !isExtracting, !isRegisteringDefaultHandler else { return }
        isRegisteringDefaultHandler = true
        defaultHandlerMessage = ApplicationLanguage.localizedString("Waiting for macOS confirmation…")

        Task {
            let result = await defaultHandler.setAsDefaultHandler()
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
}
