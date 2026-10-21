import Combine
import Foundation

@MainActor
final class BeaglexManager: ObservableObject {
    @Published private(set) var findings: [BeaglexFinding] = []
    @Published private(set) var isScanning = false
    @Published private(set) var hasScanned = false
    @Published private(set) var progress = 0.0
    @Published private(set) var statusMessage = "Ready to scan"
    @Published private(set) var malwareScanMessage = ""
    @Published private(set) var lastScanDate: Date?

    func scan(using clamAVManager: ClamAVManager) async {
        guard !isScanning else { return }
        isScanning = true
        progress = 0.02
        statusMessage = "Checking ClamAV and virus signatures…"
        malwareScanMessage = ""

        await clamAVManager.refreshStatus()
        var results: [BeaglexFinding] = []
        if let malwareFindings = await scanMalware(using: clamAVManager) {
            results.append(contentsOf: malwareFindings)
        }

        statusMessage = "Checking launch items, network connections, and permissions…"
        progress = 0.20
        let launchItems = Task.detached(priority: .utility) {
            BeaglexLaunchItemScanner().scan()
        }
        let networkConnections = Task.detached(priority: .utility) {
            BeaglexNetworkScanner().scan()
        }
        let permissions = Task.detached(priority: .utility) {
            BeaglexPermissionScanner().scan()
        }

        let (launchFindings, networkFindings, permissionFindings) = await (
            launchItems.value,
            networkConnections.value,
            permissions.value
        )
        results.append(contentsOf: launchFindings)
        progress = 0.56
        results.append(contentsOf: networkFindings)
        progress = 0.82
        results.append(contentsOf: permissionFindings)

        findings = results.sorted {
            if $0.severity.rawValue != $1.severity.rawValue {
                return severityRank($0.severity) > severityRank($1.severity)
            }
            return $0.category.rawValue < $1.category.rawValue
        }
        progress = 1
        hasScanned = true
        lastScanDate = Date()
        if findings.isEmpty {
            statusMessage = malwareScanMessage.hasPrefix("Scanned ")
                ? "No issues found"
                : "Checks complete · file malware scan unavailable"
        } else {
            statusMessage = "Scan complete · \(findings.count) item(s) to review"
        }
        isScanning = false
    }

    private func scanMalware(using clamAVManager: ClamAVManager) async -> [BeaglexFinding]? {
        guard clamAVManager.isInstalled else {
            malwareScanMessage = "ClamAV is not installed, so file malware scanning was skipped."
            return nil
        }
        guard clamAVManager.hasSignatures else {
            malwareScanMessage = "Virus signatures are missing. Update them in ClamAV before scanning files."
            return nil
        }

        let fileManager = FileManager.default
        let targets = [
            fileManager.homeDirectoryForCurrentUser.appendingPathComponent("Library/LaunchAgents"),
            URL(fileURLWithPath: "/Library/LaunchAgents", isDirectory: true),
            URL(fileURLWithPath: "/Library/LaunchDaemons", isDirectory: true),
            URL(fileURLWithPath: "/tmp", isDirectory: true)
        ].filter { fileManager.fileExists(atPath: $0.path) }

        statusMessage = "Scanning common malware locations with ClamAV…"
        progress = 0.08
        await clamAVManager.scan(targets)

        if let error = clamAVManager.operationError {
            malwareScanMessage = "ClamAV could not complete the file scan: \(error)"
            return nil
        }

        malwareScanMessage = "Scanned \(targets.count) common malware location(s) with ClamAV."
        return clamAVManager.detectedFiles.map { detection in
            BeaglexFinding(
                category: .malware,
                severity: .critical,
                title: detection.threat,
                detail: detection.path,
                path: detection.path
            )
        }
    }

    private func severityRank(_ severity: BeaglexFinding.Severity) -> Int {
        switch severity {
        case .info: return 0
        case .warning: return 1
        case .critical: return 2
        }
    }
}
