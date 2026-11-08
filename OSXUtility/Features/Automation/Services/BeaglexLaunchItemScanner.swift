import Foundation

struct BeaglexLaunchItemScanner {
    private let directories: [(path: String, label: String)] = [
        ("~/Library/LaunchAgents", "User LaunchAgent"),
        ("/Library/LaunchAgents", "System LaunchAgent"),
        ("/Library/LaunchDaemons", "System LaunchDaemon")
    ]

    func scan() -> [BeaglexFinding] {
        let fileManager = FileManager.default
        var findings: [BeaglexFinding] = []

        for directory in directories {
            let path = NSString(string: directory.path).expandingTildeInPath
            guard let files = try? fileManager.contentsOfDirectory(atPath: path) else { continue }

            for file in files where file.hasSuffix(".plist") {
                let plistPath = (path as NSString).appendingPathComponent(file)
                guard let data = try? Data(contentsOf: URL(fileURLWithPath: plistPath)),
                      let plist = try? PropertyListSerialization.propertyList(from: data, format: nil),
                      let dictionary = plist as? [String: Any] else {
                    continue
                }

                guard let executable = executablePath(in: dictionary) else {
                    findings.append(BeaglexFinding(
                        category: category(for: directory.label),
                        severity: .warning,
                        title: "\(file) has no executable entry",
                        detail: "The \(directory.label) plist does not specify Program or ProgramArguments.",
                        path: plistPath
                    ))
                    continue
                }

                guard fileManager.fileExists(atPath: executable) else {
                    findings.append(BeaglexFinding(
                        category: category(for: directory.label),
                        severity: .warning,
                        title: "\(file) points to a missing binary",
                        detail: "Executable path: \(executable)",
                        path: plistPath
                    ))
                    continue
                }

                if !BeaglexCodeSignatureChecker.isSigned(at: executable) {
                    findings.append(BeaglexFinding(
                        category: category(for: directory.label),
                        severity: .warning,
                        title: "\(file) starts an unsigned binary",
                        detail: "\(directory.label): \(executable)",
                        path: plistPath
                    ))
                }
            }
        }

        return findings
    }

    private func category(for label: String) -> BeaglexFinding.Category {
        label == "System LaunchDaemon" ? .service : .startupItem
    }

    private func executablePath(in dictionary: [String: Any]) -> String? {
        let candidate = (dictionary["ProgramArguments"] as? [String])?.first
            ?? dictionary["Program"] as? String
        guard let candidate, !candidate.isEmpty else { return nil }

        let expanded = NSString(string: candidate).expandingTildeInPath
        if expanded.hasPrefix("/") { return expanded }

        let searchDirectories = ["/usr/bin", "/bin", "/usr/sbin", "/sbin", "/opt/local/bin", "/opt/homebrew/bin"]
        return searchDirectories
            .map { URL(fileURLWithPath: $0, isDirectory: true).appendingPathComponent(expanded).path }
            .first { FileManager.default.isExecutableFile(atPath: $0) }
            ?? expanded
    }
}
