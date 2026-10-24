import Foundation

struct BeagleXQuarantineService {
    func moveToTrash(_ finding: BeaglexFinding, using portsManager: PortsManager) async throws {
        guard finding.category == .malware,
              let path = finding.path else { throw CocoaError(.fileWriteNoPermission) }
        let url = URL(fileURLWithPath: path).standardizedFileURL
        let isAllowed = await Task.detached(priority: .utility) {
            let home = FileManager.default.homeDirectoryForCurrentUser.standardizedFileURL.path + "/"
            let allowedSystemRoots = ["/Library/LaunchAgents/", "/Library/LaunchDaemons/", "/tmp/"]
            return (url.path.hasPrefix(home) || allowedSystemRoots.contains(where: url.path.hasPrefix))
                && !url.path.hasPrefix("/System/")
                && FileManager.default.fileExists(atPath: url.path)
        }.value
        guard isAllowed else {
            throw CocoaError(.fileWriteNoPermission)
        }

        do {
            try await Task.detached(priority: .userInitiated) {
                var resultingURL: NSURL?
                try FileManager.default.trashItem(at: url, resultingItemURL: &resultingURL)
            }.value
        } catch {
            try await moveWithAdministratorAuthorization(url, using: portsManager)
        }
    }

    private func moveWithAdministratorAuthorization(_ url: URL, using portsManager: PortsManager) async throws {
        let paths = try await Task.detached(priority: .utility) {
            let trash = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".Trash", isDirectory: true)
            try FileManager.default.createDirectory(at: trash, withIntermediateDirectories: true)
            return (
                source: url.path,
                destination: trash.appendingPathComponent(UUID().uuidString + "-" + url.lastPathComponent).path
            )
        }.value
        let command = "/bin/mv -- \(Self.shellQuote(paths.source)) \(Self.shellQuote(paths.destination)) && /usr/sbin/chown -R \(Self.shellQuote(NSUserName())) \(Self.shellQuote(paths.destination))"
        _ = try await portsManager.runPrivilegedCommand(command)
    }

    private static func shellQuote(_ value: String) -> String {
        "'" + value.replacingOccurrences(of: "'", with: "'\\''") + "'"
    }
}
