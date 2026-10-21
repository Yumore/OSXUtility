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

    private func updatePollingState() {
        let shouldPoll = (settings.isEnabled && !settings.enabledMetrics.isEmpty)
            || !detailedStatsSessions.isEmpty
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
            if includesDetailedStats {
                enabledMetrics.formUnion(MenuBarMetric.allCases)
            }
            let nextSnapshot = await sampler.sample(
                metrics: enabledMetrics,
                includeDetailedMemory: includesDetailedStats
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
