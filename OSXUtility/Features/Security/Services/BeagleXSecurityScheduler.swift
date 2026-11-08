import Combine
import Foundation

@MainActor
final class BeagleXSecurityScheduler: ObservableObject {
    enum Schedule: String, CaseIterable, Identifiable {
        case off = "Off"
        case daily = "Daily"
        case weekly = "Weekly"

        var id: String { rawValue }
        var interval: TimeInterval? {
            switch self {
            case .off: nil
            case .daily: 24 * 60 * 60
            case .weekly: 7 * 24 * 60 * 60
            }
        }
    }

    @Published private(set) var findings: [BeaglexFinding] = []
    @Published private(set) var isScanning = false
    @Published private(set) var statusMessage = "Ready to scan"
    @Published private(set) var lastScanDate: Date?
    @Published var schedule: Schedule = Schedule(rawValue: UserDefaults.standard.string(forKey: "BeagleX.scanSchedule") ?? "Off") ?? .off {
        didSet {
            let scheduleValue = schedule.rawValue
            persistenceQueue.async {
                UserDefaults.standard.set(scheduleValue, forKey: "BeagleX.scanSchedule")
            }
            OperationLogFile.shared.record("[设置] 本地安全扫描计划已改为：\(scheduleValue)")
        }
    }

    private let clamAVManager = ClamAVManager()
    private let scanner = BeaglexManager()
    private let signatureScanner = BeagleXMalwareSignatureScanner()
    private let processVisibilityScanner = BeagleXProcessVisibilityScanner()
    private let hostsIntegrityScanner = BeagleXHostsIntegrityScanner()
    private let rootkitScanner = MachuntRootkitScanner()
    private let persistenceQueue = DispatchQueue(label: "com.yumore.OSXUtility.security-scheduler-persistence", qos: .utility)
    private var scheduleTask: Task<Void, Never>?

    init() {
        let time = UserDefaults.standard.double(forKey: "BeagleX.lastScheduledScan")
        lastScanDate = time > 0 ? Date(timeIntervalSince1970: time) : nil
    }

    func runScan(using portsManager: PortsManager) async {
        guard !isScanning else { return }
        isScanning = true
        statusMessage = "Scanning files, processes, startup items, and system configuration…"
        portsManager.appendConsoleLog("[BeagleX] Starting local security and rootkit scan…")
        portsManager.appendConsoleLog("[BeagleX] Checking hidden-process visibility across libproc and KERN_PROC_ALL…")
        portsManager.appendConsoleLog("[BeagleX] Checking the OSXHosts managed-block fingerprint…")
        portsManager.appendConsoleLog("[BeagleX] Starting bundled Machunt read-only audit…")

        async let processVisibilityFindings = processVisibilityScanner.scan()
        async let hostsIntegrityFindings = hostsIntegrityScanner.scan()
        async let rootkitOutcome = rootkitScanner.scan()
        await scanner.scan(using: clamAVManager)
        let signatures = await signatureScanner.scan()
        let visibilityFindings = await processVisibilityFindings
        let hostsFindings = await hostsIntegrityFindings
        let rootkit = await rootkitOutcome
        let scannerFindings = scanner.findings
        let scanSummary = await Task.detached(priority: .utility) {
            let combinedFindings = scannerFindings + signatures + visibilityFindings + hostsFindings + rootkit.findings
            let orderedFindings = combinedFindings.sorted { Self.rank($0.severity) > Self.rank($1.severity) }
            return (
                findings: orderedFindings,
                reviewCount: orderedFindings.filter { $0.severity != .info }.count,
                hasInformationalFindings: orderedFindings.contains { $0.severity == .info }
            )
        }.value
        findings = scanSummary.findings
        lastScanDate = Date()
        let scanTimestamp = lastScanDate?.timeIntervalSince1970
        persistenceQueue.async {
            UserDefaults.standard.set(scanTimestamp, forKey: "BeagleX.lastScheduledScan")
        }
        let reviewCount = scanSummary.reviewCount
        let coverage = rootkit.hasElevatedPrivileges ? "" : " · system coverage limited"
        if !rootkit.engineAvailable {
            let reviewSummary = reviewCount > 0 ? " · \(reviewCount) item(s) to review" : ""
            statusMessage = "Scan complete · open-source rootkit audit unavailable\(reviewSummary)"
        } else if reviewCount > 0 {
            statusMessage = "Scan complete · \(reviewCount) item(s) to review\(coverage)"
        } else if scanSummary.hasInformationalFindings {
            statusMessage = "Scan complete · no review signals · see informational notes\(coverage)"
        } else {
            statusMessage = "\(scanner.statusMessage)\(coverage)"
        }
        portsManager.appendConsoleLog("[BeagleX] \(statusMessage)")
        for note in rootkit.notes {
            portsManager.appendConsoleLog("[Machunt] \(note)")
        }
        portsManager.appendConsoleLog("[BeagleX] Process visibility check returned \(visibilityFindings.count) item(s).")
        portsManager.appendConsoleLog("[BeagleX] Hosts integrity check returned \(hostsFindings.count) item(s).")
        portsManager.appendConsoleLog("[Machunt] Rootkit and persistence audit returned \(rootkit.findings.count) item(s).")
        if !clamAVManager.operationOutput.isEmpty {
            portsManager.appendConsoleLog("[BeagleX] ClamAV output:\n\(clamAVManager.operationOutput)")
        }
        isScanning = false
    }

    func runScheduleLoop(using portsManager: PortsManager) async {
        while !Task.isCancelled {
            if let interval = schedule.interval,
               lastScanDate.map({ Date().timeIntervalSince($0) >= interval }) ?? true {
                await portsManager.withOperationLog("Run scheduled local security and rootkit scan") {
                    await self.runScan(using: portsManager)
                }
            }
            do {
                try await Task.sleep(for: .seconds(60))
            } catch {
                return
            }
        }
    }

    func startScheduleLoop(using portsManager: PortsManager) {
        guard scheduleTask == nil else { return }
        scheduleTask = Task { [weak self] in
            guard let self else { return }
            await self.runScheduleLoop(using: portsManager)
        }
    }

    nonisolated private static func rank(_ severity: BeaglexFinding.Severity) -> Int {
        switch severity {
        case .info: 0
        case .warning: 1
        case .critical: 2
        }
    }
}
