import Combine
import Foundation

@MainActor
final class SystemMetricsMonitor: ObservableObject {
    @Published private(set) var snapshot = SystemMetricsSnapshot()

    private let settings: MenuBarMonitoringSettings
    private let sampler = SystemMetricsSampler()
    private var pollingTask: Task<Void, Never>?
    private var settingsSubscription: AnyCancellable?

    init(settings: MenuBarMonitoringSettings) {
        self.settings = settings
        settingsSubscription = settings.objectWillChange.sink { [weak self] in
            Task { @MainActor in
                self?.updatePollingState()
            }
        }
        updatePollingState()
    }

    private func updatePollingState() {
        let shouldPoll = settings.isEnabled && !settings.enabledMetrics.isEmpty
        if shouldPoll, pollingTask == nil {
            pollingTask = Task { [weak self] in
                await self?.poll()
            }
        } else if !shouldPoll {
            pollingTask?.cancel()
            pollingTask = nil
            sampler.resetBaselines()
            snapshot = SystemMetricsSnapshot()
        }
    }

    private func poll() async {
        while !Task.isCancelled {
            snapshot = sampler.sample(metrics: settings.enabledMetrics)
            do {
                try await Task.sleep(for: .seconds(2))
            } catch {
                return
            }
        }
    }
}
