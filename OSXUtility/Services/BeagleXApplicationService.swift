import Foundation

struct BeagleXApplicationService {
    func size(ofApplicationAt path: String) async -> Int64 {
        await Task.detached(priority: .utility) {
            Self.size(of: URL(fileURLWithPath: path))
        }.value
    }

    func discover() async -> [BeagleXManagedApp] {
        await Task.detached(priority: .utility) {
            let manager = FileManager.default
            let home = manager.homeDirectoryForCurrentUser
            let roots = [URL(fileURLWithPath: "/Applications", isDirectory: true), home.appendingPathComponent("Applications", isDirectory: true)]
            var apps: [BeagleXManagedApp] = []
            var visited = Set<String>()

            for root in roots where manager.fileExists(atPath: root.path) {
                let children = (try? manager.contentsOfDirectory(at: root, includingPropertiesForKeys: [.isPackageKey])) ?? []
                for appURL in children where appURL.pathExtension == "app" {
                    guard let bundle = Bundle(url: appURL), let bundleID = bundle.bundleIdentifier,
                          visited.insert(bundleID).inserted else { continue }
                    let info = bundle.infoDictionary ?? [:]
                    let name = (info["CFBundleDisplayName"] as? String) ?? (info["CFBundleName"] as? String) ?? appURL.deletingPathExtension().lastPathComponent
                    let leftovers = Self.leftoverPaths(bundleID: bundleID, name: name, home: home)
                    apps.append(BeagleXManagedApp(
                        bundleIdentifier: bundleID,
                        name: name,
                        version: (info["CFBundleShortVersionString"] as? String) ?? "—",
                        path: appURL.path,
                        sizeBytes: Self.size(of: appURL),
                        leftoverPaths: leftovers
                    ))
                }
            }
            return apps.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
        }.value
    }

    func uninstall(_ app: BeagleXManagedApp, includeLeftovers: Bool, using portsManager: PortsManager) async throws {
        let manager = FileManager.default
        let appURL = URL(fileURLWithPath: app.path).standardizedFileURL
        let home = manager.homeDirectoryForCurrentUser.standardizedFileURL.path
        let userApplications = ["/Applications/", home + "/Applications/"]
        guard userApplications.contains(where: appURL.path.hasPrefix), !app.isSystemApp else {
            throw CocoaError(.fileWriteNoPermission)
        }

        var targets = [appURL]
        if includeLeftovers {
            let libraryRoot = manager.homeDirectoryForCurrentUser.appendingPathComponent("Library", isDirectory: true).standardizedFileURL.path + "/"
            targets += app.leftoverPaths.map { URL(fileURLWithPath: $0).standardizedFileURL }
                .filter { $0.path.hasPrefix(libraryRoot) }
        }

        var errors: [String] = []
        for url in targets where manager.fileExists(atPath: url.path) {
            do {
                var resultingURL: NSURL?
                try manager.trashItem(at: url, resultingItemURL: &resultingURL)
            } catch {
                do {
                    try await moveToUserTrash(url, using: portsManager)
                } catch {
                    errors.append("\(url.path): \(error.localizedDescription)")
                }
            }
        }
        if !errors.isEmpty {
            throw NSError(domain: "BeagleX.Uninstaller", code: 1, userInfo: [NSLocalizedDescriptionKey: errors.joined(separator: "\n")])
        }
    }

    private func moveToUserTrash(_ url: URL, using portsManager: PortsManager) async throws {
        let trash = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".Trash", isDirectory: true)
        try FileManager.default.createDirectory(at: trash, withIntermediateDirectories: true)
        let destination = trash.appendingPathComponent(UUID().uuidString + "-" + url.lastPathComponent)
        let command = "/bin/mv -- \(Self.shellQuote(url.path)) \(Self.shellQuote(destination.path)) && /usr/sbin/chown -R \(Self.shellQuote(NSUserName())) \(Self.shellQuote(destination.path))"
        _ = try await portsManager.runPrivilegedCommand(command)
    }

    private static func leftoverPaths(bundleID: String, name: String, home: URL) -> [String] {
        let safeName = name.replacingOccurrences(of: "/", with: "").replacingOccurrences(of: "..", with: "")
        let safeBundleID = bundleID.replacingOccurrences(of: "/", with: "").replacingOccurrences(of: "..", with: "")
        let library = home.appendingPathComponent("Library", isDirectory: true)
        let candidates = [
            library.appendingPathComponent("Application Support/\(safeName)"),
            library.appendingPathComponent("Application Support/\(safeBundleID)"),
            library.appendingPathComponent("Caches/\(safeBundleID)"),
            library.appendingPathComponent("Caches/\(safeName)"),
            library.appendingPathComponent("Preferences/\(safeBundleID).plist"),
            library.appendingPathComponent("Logs/\(safeBundleID)"),
            library.appendingPathComponent("Containers/\(safeBundleID)"),
            library.appendingPathComponent("Saved Application State/\(safeBundleID).savedState")
        ]
        return candidates.filter { FileManager.default.fileExists(atPath: $0.path) }.map(\.path)
    }

    private static func size(of url: URL) -> Int64 {
        guard let enumerator = FileManager.default.enumerator(at: url, includingPropertiesForKeys: [.fileSizeKey]) else { return 0 }
        var total: Int64 = 0
        for case let file as URL in enumerator {
            total += Int64((try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0)
        }
        return total
    }

    private static func shellQuote(_ value: String) -> String {
        "'" + value.replacingOccurrences(of: "'", with: "'\\''") + "'"
    }
}
