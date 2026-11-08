import Combine
import Foundation

private struct PersistedAutomationState: Sendable {
    let warningThreshold: Double
    let criticalThreshold: Double
    let emergencyThreshold: Double
    let warningHoldSeconds: Double
    let criticalHoldSeconds: Double
    let emergencyHoldSeconds: Double
    let autoPurgeEnabled: Bool
    let history: [BeagleXMemoryPoint]
    let processHistory: [BeagleXProcessHistoryPoint]
    let alerts: [BeagleXAlertEvent]
    let actions: [BeagleXActionEvent]
}

private enum BeagleXAutomationPersistence {
    private static let queue = DispatchQueue(
        label: "com.yumore.OSXUtility.automation-persistence",
        qos: .utility
    )

    static func load() -> PersistedAutomationState {
        let settings = decode([String: Double].self, from: "BeagleX.automationSettings", defaultValue: [:])
        let warningThreshold = min(max(settings["warningThreshold"] ?? 80, 50), 95)
        let criticalThreshold = min(max(settings["criticalThreshold"] ?? 92, max(60, warningThreshold + 1)), 99)
        let emergencyThreshold = min(max(settings["emergencyThreshold"] ?? 97, max(70, criticalThreshold + 1)), 100)

        return PersistedAutomationState(
            warningThreshold: warningThreshold,
            criticalThreshold: criticalThreshold,
            emergencyThreshold: emergencyThreshold,
            warningHoldSeconds: settings["warningHoldSeconds"] ?? 60,
            criticalHoldSeconds: settings["criticalHoldSeconds"] ?? 30,
            emergencyHoldSeconds: settings["emergencyHoldSeconds"] ?? 10,
            autoPurgeEnabled: settings["autoPurgeEnabled"] == 1,
            history: decode([BeagleXMemoryPoint].self, from: "BeagleX.memoryHistory", defaultValue: []),
            processHistory: decode([BeagleXProcessHistoryPoint].self, from: "BeagleX.processHistory", defaultValue: []),
            alerts: decode([BeagleXAlertEvent].self, from: "BeagleX.alertHistory", defaultValue: []),
            actions: decode([BeagleXActionEvent].self, from: "BeagleX.actionHistory", defaultValue: [])
        )
    }

    static func save<Value: Encodable & Sendable>(_ value: Value, key: String) {
        queue.async {
            guard let data = try? JSONEncoder().encode(value) else { return }
            UserDefaults.standard.set(data, forKey: key)
        }
    }

    private static func decode<Value: Decodable>(
        _ type: Value.Type,
        from key: String,
        defaultValue: Value
    ) -> Value {
        guard let data = UserDefaults.standard.data(forKey: key),
              let value = try? JSONDecoder().decode(type, from: data) else {
            return defaultValue
        }
        return value
    }
}

@MainActor
final class BeagleXAutomationManager: ObservableObject {
    private var history: [BeagleXMemoryPoint] = []
    @Published private(set) var chartHistory: [BeagleXMemoryPoint] = []
    private var processHistory: [BeagleXProcessHistoryPoint] = []
    @Published private(set) var processNames: [String] = []
    @Published private(set) var processChartHistoryByName: [String: [BeagleXProcessHistoryPoint]] = [:]
    @Published private(set) var liveProcesses: [OSXStatsProcess] = []
    @Published private(set) var alerts: [BeagleXAlertEvent] = []
    @Published private(set) var actions: [BeagleXActionEvent] = []
    @Published private(set) var statusMessage = "Monitoring is ready"
    @Published private(set) var isPurgingMemory = false
    @Published private(set) var isLoadingPersistedState = true
    @Published var warningThreshold = 80.0 { didSet { saveSettingsIfLoaded() } }
    @Published var criticalThreshold = 92.0 { didSet { saveSettingsIfLoaded() } }
    @Published var emergencyThreshold = 97.0 { didSet { saveSettingsIfLoaded() } }
    @Published var warningHoldSeconds = 60.0 { didSet { saveSettingsIfLoaded() } }
    @Published var criticalHoldSeconds = 30.0 { didSet { saveSettingsIfLoaded() } }
    @Published var emergencyHoldSeconds = 10.0 { didSet { saveSettingsIfLoaded() } }
    @Published var autoPurgeEnabled = false { didSet { saveSettingsIfLoaded() } }

    private let historyKey = "BeagleX.memoryHistory"
    private let processHistoryKey = "BeagleX.processHistory"
    private let settingsKey = "BeagleX.automationSettings"
    private let alertsKey = "BeagleX.alertHistory"
    private let actionsKey = "BeagleX.actionHistory"
    private var warningSince: Date?
    private var criticalSince: Date?
    private var emergencySince: Date?
    private var lastAlertAt: Date?
    private var lastAlertLevel: BeagleXAlertEvent.Level?
    private var lastPurgeAt: Date?
    private var lastProcessRecordAt: Date?
    private var monitoringTask: Task<Void, Never>?
    private let monitoringSessionID = UUID()
    init() {
        Task { [weak self] in
            let loadedState = await Task.detached(priority: .utility) {
                let state = BeagleXAutomationPersistence.load()
                let processCharts = Self.makeProcessChartData(state.processHistory)
                return (
                    state: state,
                    chartHistory: Self.downsampleMemoryHistory(state.history),
                    processNames: processCharts.names,
                    processCharts: processCharts.charts
                )
            }.value
            guard let self else { return }
            let state = loadedState.state
            self.warningThreshold = state.warningThreshold
            self.criticalThreshold = state.criticalThreshold
            self.emergencyThreshold = state.emergencyThreshold
            self.warningHoldSeconds = state.warningHoldSeconds
            self.criticalHoldSeconds = state.criticalHoldSeconds
            self.emergencyHoldSeconds = state.emergencyHoldSeconds
            self.autoPurgeEnabled = state.autoPurgeEnabled
            self.history = state.history
            self.chartHistory = loadedState.chartHistory
            self.processHistory = state.processHistory
            self.processNames = loadedState.processNames
            self.processChartHistoryByName = loadedState.processCharts
            self.alerts = state.alerts
            self.actions = state.actions
            self.isLoadingPersistedState = false
        }
    }

    func record(_ snapshot: SystemMetricsSnapshot) async -> BeagleXAlertEvent? {
        guard let usedPercent = snapshot.memoryUsedPercent,
              let freeBytes = snapshot.memoryFreeBytes else { return nil }
        let now = Date()
        if history.last.map({ now.timeIntervalSince($0.date) >= 4 }) ?? true {
            let point = BeagleXMemoryPoint(
                date: now,
                usedPercent: usedPercent,
                freeBytes: freeBytes,
                swapOutBytesPerSecond: snapshot.swapOutBytesPerSecond ?? 0
            )
            let existingHistory = history
            let updatedHistory = await Task.detached(priority: .utility) {
                var updated = existingHistory
                updated.append(point)
                updated.removeAll { now.timeIntervalSince($0.date) > 24 * 60 * 60 }
                return (history: updated, chart: Self.downsampleMemoryHistory(updated))
            }.value
            history = updatedHistory.history
            chartHistory = updatedHistory.chart
            persist(history, key: historyKey)
        }

        updateHold(&warningSince, active: usedPercent >= warningThreshold, now: now)
        updateHold(&criticalSince, active: usedPercent >= criticalThreshold, now: now)
        updateHold(&emergencySince, active: usedPercent >= emergencyThreshold || (snapshot.swapOutBytesPerSecond ?? 0) > 32 * 1_024 * 1_024, now: now)

        let level: BeagleXAlertEvent.Level?
        if held(emergencySince, seconds: emergencyHoldSeconds, now: now) { level = .emergency }
        else if held(criticalSince, seconds: criticalHoldSeconds, now: now) { level = .critical }
        else if held(warningSince, seconds: warningHoldSeconds, now: now) { level = .warning }
        else { level = nil }

        guard let level else { return nil }
        let cooldownElapsed = lastAlertAt.map { now.timeIntervalSince($0) > 300 } ?? true
        let escalated = lastAlertLevel.map { Self.rank(level) > Self.rank($0) } ?? false
        guard cooldownElapsed || escalated else { return nil }
        let event = BeagleXAlertEvent(level: level, message: "Memory use is \(Int(usedPercent.rounded()))%.")
        alerts.insert(event, at: 0)
        alerts = Array(alerts.prefix(100))
        lastAlertAt = now
        lastAlertLevel = level
        statusMessage = event.message
        persist(alerts, key: alertsKey)
        return event
    }

    func startMonitoring(using portsManager: PortsManager, metricsMonitor: SystemMetricsMonitor) {
        guard monitoringTask == nil else { return }
        metricsMonitor.beginMetricsSession(monitoringSessionID, metrics: [.cpu, .memory, .network])
        monitoringTask = Task { [weak self] in
            guard let self else { return }
            while !Task.isCancelled {
                if let event = await self.record(metricsMonitor.snapshot) {
                    portsManager.appendConsoleLog("[BeagleX] \(event.level.title): \(event.message)")
                    if self.autoPurgeEnabled && event.level != .warning {
                        await self.purgeMemory(using: portsManager)
                    }
                }
                let processes = await Task.detached(priority: .utility) {
                    OSXStatsProcessSampler().topProcesses(limit: 10)
                }.value
                self.liveProcesses = processes
                await self.recordProcesses(processes)
                do {
                    try await Task.sleep(for: .seconds(5))
                } catch {
                    return
                }
            }
        }
    }

    func recordProcesses(_ processes: [OSXStatsProcess]) async {
        let now = Date()
        guard lastProcessRecordAt.map({ now.timeIntervalSince($0) >= 60 }) ?? true else { return }
        lastProcessRecordAt = now
        let existingHistory = processHistory
        let update = await Task.detached(priority: .utility) {
            var updatedHistory = existingHistory
            updatedHistory.append(contentsOf: processes.map {
                BeagleXProcessHistoryPoint(date: now, pid: $0.pid, name: $0.name, memoryBytes: $0.memoryBytes, cpuPercent: $0.cpuPercent)
            })
            updatedHistory.removeAll { now.timeIntervalSince($0.date) > 24 * 60 * 60 }
            if updatedHistory.count > 20_000 {
                updatedHistory.removeFirst(updatedHistory.count - 20_000)
            }
            return (history: updatedHistory, charts: Self.makeProcessChartData(updatedHistory))
        }.value
        processHistory = update.history
        processNames = update.charts.names
        processChartHistoryByName = update.charts.charts
        persist(processHistory, key: processHistoryKey)
    }

    func recordAction(_ action: String, target: String, detail: String) {
        actions.insert(BeagleXActionEvent(action: action, target: target, detail: detail), at: 0)
        actions = Array(actions.prefix(200))
        persist(actions, key: actionsKey)
    }

    func purgeMemory(using portsManager: PortsManager) async {
        guard !isPurgingMemory else { return }
        isPurgingMemory = true
        defer { isPurgingMemory = false }
        guard lastPurgeAt.map({ Date().timeIntervalSince($0) > 300 }) ?? true else {
            statusMessage = "Automatic purge is cooling down."
            return
        }
        do {
            _ = try await portsManager.runPrivilegedCommand("/usr/sbin/purge")
            lastPurgeAt = Date()
            statusMessage = "Memory purge completed."
            recordAction("Purge Memory", target: "macOS memory cache", detail: statusMessage)
        } catch {
            statusMessage = "Memory purge failed: \(error.localizedDescription)"
            recordAction("Purge Memory", target: "macOS memory cache", detail: statusMessage)
        }
    }

    func clearAlertHistory() {
        alerts.removeAll()
        persist(alerts, key: alertsKey)
    }

    private func updateHold(_ start: inout Date?, active: Bool, now: Date) {
        if active {
            if start == nil { start = now }
        } else {
            start = nil
        }
    }

    private func held(_ start: Date?, seconds: Double, now: Date) -> Bool {
        guard let start else { return false }
        return now.timeIntervalSince(start) >= seconds
    }

    private func saveSettings() {
        let settings: [String: Double] = [
            "warningThreshold": warningThreshold,
            "criticalThreshold": criticalThreshold,
            "emergencyThreshold": emergencyThreshold,
            "warningHoldSeconds": warningHoldSeconds,
            "criticalHoldSeconds": criticalHoldSeconds,
            "emergencyHoldSeconds": emergencyHoldSeconds,
            "autoPurgeEnabled": autoPurgeEnabled ? 1 : 0
        ]
        persist(settings, key: settingsKey)
    }

    private func saveSettingsIfLoaded() {
        guard !isLoadingPersistedState else { return }
        saveSettings()
    }

    private func persist<T: Encodable & Sendable>(_ value: T, key: String) {
        BeagleXAutomationPersistence.save(value, key: key)
    }

    private static func rank(_ level: BeagleXAlertEvent.Level) -> Int {
        switch level {
        case .warning: 0
        case .critical: 1
        case .emergency: 2
        }
    }

    nonisolated private static func makeProcessChartData(
        _ points: [BeagleXProcessHistoryPoint]
    ) -> (names: [String], charts: [String: [BeagleXProcessHistoryPoint]]) {
        let groups = Dictionary(grouping: points, by: \.name)
        let charts = groups.mapValues { downsampleProcessHistory($0) }
        return (groups.keys.sorted(), charts)
    }

    nonisolated private static func downsampleMemoryHistory(
        _ points: [BeagleXMemoryPoint],
        maximumPoints: Int = 600
    ) -> [BeagleXMemoryPoint] {
        guard points.count > maximumPoints, maximumPoints >= 2 else { return points }
        let bucketCount = maximumPoints / 2
        var sampled: [BeagleXMemoryPoint] = []
        sampled.reserveCapacity(maximumPoints)
        for bucket in 0..<bucketCount {
            let start = bucket * points.count / bucketCount
            let end = max(start + 1, (bucket + 1) * points.count / bucketCount)
            let range = start..<min(end, points.count)
            guard let minimumIndex = range.min(by: { points[$0].usedPercent < points[$1].usedPercent }),
                  let maximumIndex = range.max(by: { points[$0].usedPercent < points[$1].usedPercent }) else { continue }
            if minimumIndex == maximumIndex {
                sampled.append(points[minimumIndex])
            } else if minimumIndex < maximumIndex {
                sampled.append(points[minimumIndex])
                sampled.append(points[maximumIndex])
            } else {
                sampled.append(points[maximumIndex])
                sampled.append(points[minimumIndex])
            }
        }
        if let last = points.last, sampled.last?.id != last.id { sampled.append(last) }
        return sampled
    }

    nonisolated private static func downsampleProcessHistory(
        _ points: [BeagleXProcessHistoryPoint],
        maximumPoints: Int = 600
    ) -> [BeagleXProcessHistoryPoint] {
        guard points.count > maximumPoints, maximumPoints >= 2 else { return points }
        let bucketCount = maximumPoints / 2
        var sampled: [BeagleXProcessHistoryPoint] = []
        sampled.reserveCapacity(maximumPoints)
        for bucket in 0..<bucketCount {
            let start = bucket * points.count / bucketCount
            let end = max(start + 1, (bucket + 1) * points.count / bucketCount)
            let range = start..<min(end, points.count)
            guard let minimumIndex = range.min(by: { points[$0].memoryBytes < points[$1].memoryBytes }),
                  let maximumIndex = range.max(by: { points[$0].memoryBytes < points[$1].memoryBytes }) else { continue }
            if minimumIndex == maximumIndex {
                sampled.append(points[minimumIndex])
            } else if minimumIndex < maximumIndex {
                sampled.append(points[minimumIndex])
                sampled.append(points[maximumIndex])
            } else {
                sampled.append(points[maximumIndex])
                sampled.append(points[minimumIndex])
            }
        }
        if let last = points.last, sampled.last?.id != last.id { sampled.append(last) }
        return sampled
    }
}
