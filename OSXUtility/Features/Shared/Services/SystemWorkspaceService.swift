import AppKit
import Foundation

enum SystemWorkspaceService {
    static func open(_ url: URL) async -> Bool {
        await Task.detached(priority: .utility) {
            NSWorkspace.shared.open(url)
        }.value
    }

    static func reveal(_ url: URL) async {
        await Task.detached(priority: .utility) {
            NSWorkspace.shared.activateFileViewerSelecting([url])
        }.value
    }
}
