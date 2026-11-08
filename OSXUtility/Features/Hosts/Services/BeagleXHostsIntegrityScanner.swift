import Foundation

struct BeagleXHostsIntegrityScanner {
    private static let blockStart = "# fetch-github-hosts begin"
    private static let blockEnd = "# fetch-github-hosts end"

    func scan() async -> [BeaglexFinding] {
        await Task.detached(priority: .utility) {
            Self.scanHostsFile()
        }.value
    }

    private static func scanHostsFile() -> [BeaglexFinding] {
        guard let contents = try? String(contentsOfFile: "/etc/hosts", encoding: .utf8) else {
            return [finding(
                severity: .info,
                title: "Hosts file integrity check unavailable",
                detail: "The scanner could not read /etc/hosts."
            )]
        }

        let normalized = contents
            .replacingOccurrences(of: "\r\n", with: "\n")
            .replacingOccurrences(of: "\r", with: "\n")
        let lines = normalized.components(separatedBy: "\n")
        let startIndices = lines.indices.filter { lines[$0] == blockStart }
        let endIndices = lines.indices.filter { lines[$0] == blockEnd }

        guard !startIndices.isEmpty || !endIndices.isEmpty else { return [] }
        guard startIndices.count == 1,
              endIndices.count == 1,
              let start = startIndices.first,
              let end = endIndices.first,
              start < end else {
            return [finding(
                severity: .warning,
                title: "OSXHosts managed block markers are invalid",
                detail: "The GitHub hosts block is missing a marker, duplicated, or in the wrong order. Review /etc/hosts before updating it.",
                path: "/etc/hosts"
            )]
        }

        let currentBlock = lines[start...end].joined(separator: "\n")
        guard let expectedFingerprint = UserDefaults.standard.string(forKey: OSXHostsBlockFingerprint.userDefaultsKey) else {
            return [finding(
                severity: .info,
                title: "OSXHosts block has no saved fingerprint",
                detail: "This block predates fingerprint tracking. Refresh the GitHub hosts list in OSXHosts to establish an integrity reference.",
                path: "/etc/hosts"
            )]
        }

        let currentFingerprint = OSXHostsBlockFingerprint.make(for: currentBlock)
        guard currentFingerprint == expectedFingerprint else {
            return [finding(
                severity: .warning,
                title: "OSXHosts managed block changed",
                detail: "The GitHub hosts block differs from the last successful OSXHosts update. Review /etc/hosts before refreshing it.",
                path: "/etc/hosts"
            )]
        }

        return []
    }

    private static func finding(
        severity: BeaglexFinding.Severity,
        title: String,
        detail: String,
        path: String? = nil
    ) -> BeaglexFinding {
        BeaglexFinding(
            category: .hosts,
            severity: severity,
            title: title,
            detail: detail,
            path: path
        )
    }
}
