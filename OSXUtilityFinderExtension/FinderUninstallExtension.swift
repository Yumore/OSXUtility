import AppKit
import FinderSync
import OSLog

final class FinderUninstallExtension: FIFinderSync {
    private static let logger = Logger(subsystem: "com.yumore.OSXUtility", category: "FinderUninstallExtension")
    private let controller = FIFinderSyncController.default()

    override init() {
        super.init()
        let homeApplications = FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Applications", isDirectory: true)
        controller.directoryURLs = [
            URL(fileURLWithPath: "/Applications", isDirectory: true),
            homeApplications
        ]
    }

    override func menu(for menu: FIMenuKind) -> NSMenu? {
        guard menu == .contextualMenuForItems else { return nil }
        let selectedURLs = controller.selectedItemURLs() ?? []
        let appURLs = selectedURLs.filter(Self.isSupportedApplication)
        guard !appURLs.isEmpty else { return nil }

        let contextMenu = NSMenu(title: "OSXUtility")
        let item = NSMenuItem(
            title: appURLs.count == 1 ? "Uninstall with OSXUtility…" : "Uninstall Selected Apps with OSXUtility…",
            action: #selector(openUninstaller(_:)),
            keyEquivalent: ""
        )
        item.target = self
        contextMenu.addItem(item)
        return contextMenu
    }

    @objc private func openUninstaller(_ sender: Any?) {
        let selectedURLs = controller.selectedItemURLs() ?? []
        let appURLs = selectedURLs.filter(Self.isSupportedApplication)
        guard !appURLs.isEmpty else { return }

        var components = URLComponents()
        components.scheme = "osxutility"
        components.host = "uninstall"
        components.queryItems = appURLs.map { URLQueryItem(name: "path", value: $0.standardizedFileURL.path) }
        guard let url = components.url else {
            Self.logger.error("Unable to create the OSXUtility uninstall URL.")
            return
        }
        guard NSWorkspace.shared.open(url) else {
            Self.logger.error("Unable to open the OSXUtility uninstall URL for \(appURLs.count) app(s).")
            return
        }
        Self.logger.info("Opened OSXUtility uninstall review for \(appURLs.count) app(s).")
    }

    private static func isSupportedApplication(_ url: URL) -> Bool {
        guard url.isFileURL, url.pathExtension.lowercased() == "app" else { return false }
        let standardizedURL = url.standardizedFileURL
        let home = FileManager.default.homeDirectoryForCurrentUser.standardizedFileURL
        let roots = [
            URL(fileURLWithPath: "/Applications", isDirectory: true).standardizedFileURL,
            home.appendingPathComponent("Applications", isDirectory: true)
        ]
        return roots.contains { standardizedURL.deletingLastPathComponent() == $0 }
    }
}
