import Foundation

struct BeagleXQuarantineService {
    func moveToTrash(_ finding: BeaglexFinding, using portsManager: PortsManager) async throws {
        guard finding.category == .malware,
              let path = finding.path else { throw CocoaError(.fileWriteNoPermission) }
        let url = URL(fileURLWithPath: path).standardizedFileURL
        let home = FileManager.default.homeDirectoryForCurrentUser.standardizedFileURL.path + "/"
        let allowedSystemRoots = ["/Library/LaunchAgents/", "/Library/LaunchDaemons/", "/tmp/"]
        guard url.path.hasPrefix(home) || allowedSystemRoots.contains(where: url.path.hasPrefix),
              !url.path.hasPrefix("/System/"),
              FileManager.default.fileExists(atPath: url.path) else {
            throw CocoaError(.fileWriteNoPermission)
        }

        do {
            var resultingURL: NSURL?
            try FileManager.default.trashItem(at: url, resultingItemURL: &resultingURL)
        } catch {
            try await moveWithAdministratorAuthorization(url, using: portsManager)
        }
    }

    private func moveWithAdministratorAuthorization(_ url: URL, using portsManager: PortsManager) async throws {
        let trash = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".Trash", isDirectory: true)
        try FileManager.default.createDirectory(at: trash, withIntermediateDirectories: true)
        let destination = trash.appendingPathComponent(UUID().uuidString + "-" + url.lastPathComponent)
        let command = "/bin/mv -- \(Self.shellQuote(url.path)) \(Self.shellQuote(destination.path)) && /usr/sbin/chown -R \(Self.shellQuote(NSUserName())) \(Self.shellQuote(destination.path))"
        _ = try await portsManager.runPrivilegedCommand(command)
    }

    private static func shellQuote(_ value: String) -> String {
        "'" + value.replacingOccurrences(of: "'", with: "'\\''") + "'"
    }
}
