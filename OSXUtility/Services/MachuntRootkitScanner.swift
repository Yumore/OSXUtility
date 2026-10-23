import Foundation

struct MachuntRootkitScanner {
    struct ScanOutcome: Sendable {
        let findings: [BeaglexFinding]
        let notes: [String]
        let engineAvailable: Bool
        let hasElevatedPrivileges: Bool
    }

    private struct Summary: Decodable {
        let privileged: Bool
        let findings: [FindingRecord]
    }

    private struct FindingRecord: Decodable {
        let severity: String
        let module: String
        let message: String
    }

    func scan() async -> ScanOutcome {
        await Task.detached(priority: .utility) {
            Self.runBundledScanner()
        }.value
    }

    private static func runBundledScanner() -> ScanOutcome {
        guard let scriptURL = Bundle.main.url(forResource: "machunt", withExtension: "sh") else {
            return unavailable("The bundled Machunt script was not found in the app resources.")
        }

        let workDirectory = FileManager.default.temporaryDirectory
            .appendingPathComponent("OSXUtility-Machunt-\(UUID().uuidString)", isDirectory: true)
        do {
            try FileManager.default.createDirectory(at: workDirectory, withIntermediateDirectories: true)
        } catch {
            return unavailable("Could not prepare a temporary directory: \(error.localizedDescription)")
        }
        defer { try? FileManager.default.removeItem(at: workDirectory) }

        guard let standardOutput = FileHandle(forWritingAtPath: "/dev/null"),
              let standardError = FileHandle(forWritingAtPath: "/dev/null") else {
            return unavailable("Could not redirect scanner output to the system null device.")
        }

        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/bin/bash")
        process.arguments = [scriptURL.path, "--json", "--redact", "--no-desktop", "--app-integration"]
        process.currentDirectoryURL = workDirectory
        process.standardOutput = standardOutput
        process.standardError = standardError
        process.environment = ProcessInfo.processInfo.environment.merging(
            ["TMPDIR": workDirectory.path],
            uniquingKeysWith: { _, newValue in newValue }
        )

        do {
            try process.run()
            process.waitUntilExit()
        } catch {
            return unavailable("Machunt could not start: \(error.localizedDescription)")
        }

        guard process.terminationStatus == 0 else {
            return unavailable("Machunt exited with status \(process.terminationStatus).")
        }

        let summaries = (try? FileManager.default.contentsOfDirectory(
            at: workDirectory,
            includingPropertiesForKeys: nil
        ))?.filter { $0.lastPathComponent.hasPrefix("machunt_summary_") && $0.pathExtension == "json" } ?? []
        guard let summaryURL = summaries.sorted(by: { $0.lastPathComponent < $1.lastPathComponent }).last,
              let data = try? Data(contentsOf: summaryURL),
              let summary = try? JSONDecoder().decode(Summary.self, from: data) else {
            return unavailable("Machunt did not produce a readable JSON summary.")
        }

        let findings = summary.findings.compactMap(makeFinding(from:))
        let notes = summary.privileged
            ? ["Machunt completed with elevated privileges."]
            : ["Machunt ran without administrator privileges; visibility into some system-owned services and extensions may be limited."]
        return ScanOutcome(
            findings: findings,
            notes: notes,
            engineAvailable: true,
            hasElevatedPrivileges: summary.privileged
        )
    }

    private static func makeFinding(from record: FindingRecord) -> BeaglexFinding? {
        let module = record.module.lowercased()
        let category: BeaglexFinding.Category

        if module.contains("launchagents & launchdaemons") {
            category = .service
        } else if module.contains("login items & background tasks") {
            category = .startupItem
        } else if module.contains("kernel & system extensions") {
            category = .driver
        } else if module.contains("running processes") {
            category = .rootkit
        } else if module.contains("dns & hosts file tampering") {
            category = .hosts
        } else {
            return nil
        }

        let severity: BeaglexFinding.Severity
        switch record.severity.lowercased() {
        case "crit": severity = .critical
        case "high", "med": severity = .warning
        default: severity = .info
        }

        return BeaglexFinding(
            category: category,
            severity: severity,
            title: title(for: category, message: record.message),
            detail: detail(for: category, message: record.message),
            path: category == .hosts ? "/etc/hosts" : nil
        )
    }

    private static func title(for category: BeaglexFinding.Category, message: String) -> String {
        switch category {
        case .service: return "Suspicious service or launch daemon"
        case .startupItem: return message.hasPrefix("Registered background item:") ? String(message.dropFirst("Registered background item: ".count)) : "Startup item requires review"
        case .driver: return "Third-party kernel or system extension"
        case .hosts: return "Custom Hosts mapping"
        case .rootkit: return "Suspicious running process"
        default: return category.title
        }
    }

    private static func detail(for category: BeaglexFinding.Category, message: String) -> String {
        if category == .startupItem, message.hasPrefix("Registered background item:") {
            return "Registered macOS background item. Review its publisher and status in System Settings → General → Login Items."
        }
        return message
    }

    private static func unavailable(_ message: String) -> ScanOutcome {
        ScanOutcome(
            findings: [BeaglexFinding(
                category: .rootkit,
                severity: .info,
                title: "Open-source rootkit audit unavailable",
                detail: message
            )],
            notes: [message],
            engineAvailable: false,
            hasElevatedPrivileges: false
        )
    }
}
