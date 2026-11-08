import AppKit
import UniformTypeIdentifiers

@MainActor
final class OSXUnzipDefaultHandler {
    func setAsDefaultHandler() async -> (registered: Int, failures: [String]) {
        let applicationURL = Bundle.main.bundleURL
        var registered = 0
        var failures: [String] = []

        for archiveType in OSXUnzipArchiveType.defaultTypes {
            guard let contentType = UTType(archiveType.identifier) else {
                failures.append(archiveType.title)
                continue
            }

            if NSWorkspace.shared.urlForApplication(toOpen: contentType)?.standardizedFileURL
                == applicationURL.standardizedFileURL {
                continue
            }

            do {
                try await NSWorkspace.shared.setDefaultApplication(at: applicationURL, toOpen: contentType)
                registered += 1
            } catch {
                failures.append(archiveType.title)
                break
            }
        }

        return (registered, failures)
    }
}
