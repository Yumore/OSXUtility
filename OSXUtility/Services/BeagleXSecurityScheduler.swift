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
        didSet { UserDefaults.standard.set(schedule.rawValue, forKey: "BeagleX.scanSchedule") }
    }

    private let clamAVManager = ClamAVManager()
    private let scanner = BeaglexManager()
    private let signatureScanner = BeagleXMalwareSignatureScanner()
    private var scheduleTask: Task<Void, Never>?

    init() {
        let time = UserDefaults.standard.double(forKey: "BeagleX.lastScheduledScan")
        lastScanDate = time > 0 ? Date(timeIntervalSince1970: time) : nil
    }

    func runScan(using portsManager: PortsManager) async {
        guard !isScanning else { return }
        isScanning = true
        statusMessage = "Scanning local files and system configuration…"
        portsManager.appendConsoleLog("[BeagleX] Starting local security scan…")
        await scanner.scan(using: clamAVManager)
        let signatures = await signatureScanner.scan()
        findings = (scanner.findings + signatures).sorted { rank($0.severity) > rank($1.severity) }
        lastScanDate = Date()
        UserDefaults.standard.set(lastScanDate?.timeIntervalSince1970, forKey: "BeagleX.lastScheduledScan")
        statusMessage = findings.isEmpty ? scanner.statusMessage : "Scan complete · \(findings.count) item(s) to review"
        portsManager.appendConsoleLog("[BeagleX] \(statusMessage)")
        if !clamAVManager.operationOutput.isEmpty {
            portsManager.appendConsoleLog("[BeagleX] ClamAV output:\n\(clamAVManager.operationOutput)")
        }
        isScanning = false
    }

    func runScheduleLoop(using portsManager: PortsManager) async {
        while !Task.isCancelled {
            if let interval = schedule.interval,
               lastScanDate.map({ Date().timeIntervalSince($0) >= interval }) ?? true {
                await runScan(using: portsManager)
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

    private func rank(_ severity: BeaglexFinding.Severity) -> Int {
        switch severity {
        case .info: 0
        case .warning: 1
        case .critical: 2
        }
    }
}
