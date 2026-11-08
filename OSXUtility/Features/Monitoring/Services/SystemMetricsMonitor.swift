import Combine
import Foundation

@MainActor
final class SystemMetricsMonitor: ObservableObject {
    @Published private(set) var snapshot = SystemMetricsSnapshot()

    private let settings: MenuBarMonitoringSettings
    private let sampler = SystemMetricsSampler()
    private var pollingTask: Task<Void, Never>?
    private var settingsSubscription: AnyCancellable?
    private var detailedStatsSessions = Set<UUID>()
    private var metricSessions: [UUID: Set<MenuBarMetric>] = [:]

    init(settings: MenuBarMonitoringSettings) {
        self.settings = settings
        settingsSubscription = settings.objectWillChange.sink { [weak self] in
            Task { @MainActor in
                self?.updatePollingState()
            }
        }
        updatePollingState()
    }

    func beginDetailedStatsSession(_ id: UUID) {
        guard detailedStatsSessions.insert(id).inserted else { return }
        updatePollingState()
    }

    func endDetailedStatsSession(_ id: UUID) {
        guard detailedStatsSessions.remove(id) != nil else { return }
        updatePollingState()
    }

    func beginMetricsSession(_ id: UUID, metrics: Set<MenuBarMetric>) {
        guard metricSessions[id] == nil else { return }
        metricSessions[id] = metrics
        updatePollingState()
    }

    func endMetricsSession(_ id: UUID) {
        guard metricSessions.removeValue(forKey: id) != nil else { return }
        updatePollingState()
    }

    private func updatePollingState() {
        let shouldPoll = (settings.isEnabled && !settings.enabledMetrics.isEmpty)
            || !detailedStatsSessions.isEmpty
            || !metricSessions.isEmpty
        if shouldPoll {
            guard pollingTask == nil else { return }
            pollingTask = Task { [weak self] in
                guard let self else { return }
                await sampler.resetBaselines()
                await poll()
            }
        } else if !shouldPoll {
            pollingTask?.cancel()
            pollingTask = nil
            let sampler = sampler
            Task {
                await sampler.resetBaselines()
            }
            snapshot = SystemMetricsSnapshot()
        }
    }

    private func poll() async {
        while !Task.isCancelled {
            let includesDetailedStats = !detailedStatsSessions.isEmpty
            var enabledMetrics = settings.isEnabled ? settings.enabledMetrics : []
            for sessionMetrics in metricSessions.values {
                enabledMetrics.formUnion(sessionMetrics)
            }
            if includesDetailedStats {
                enabledMetrics.formUnion(MenuBarMetric.allCases)
            }
            let nextSnapshot = await sampler.sample(
                metrics: enabledMetrics,
                includeDetailedMemory: includesDetailedStats || !metricSessions.isEmpty,
                includeExtendedStats: includesDetailedStats
            )
            guard !Task.isCancelled else { return }
            snapshot = nextSnapshot
            do {
                try await Task.sleep(for: .seconds(2))
            } catch {
                return
            }
        }
    }
}
