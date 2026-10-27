import CoreFoundation
import Foundation

actor MenuBarAgentMonitor {
    struct Configuration: Sendable, Equatable {
        let isEnabled: Bool
        let metrics: Set<MenuBarMetric>
    }

    private let sampler = SystemMetricsSampler()
    private static let parentBundleIdentifier = "com.yumore.OSXUtility" as CFString
    private static let displayOrder: [MenuBarMetric] = [
        .cpu, .memory, .storage, .network, .gpu, .sensor, .fan
    ]

    func run(onUpdate: @escaping @MainActor (Configuration, SystemMetricsSnapshot?) -> Void) async {
        var previousConfiguration: Configuration?
        await sampler.resetBaselines()

        while !Task.isCancelled {
            let configuration = Self.readConfiguration()
            if configuration != previousConfiguration {
                await MenuBarAgentLog.shared.record("监控设置更新：\(configuration.isEnabled ? "启用" : "停用")，项目 \(configuration.metrics.map(\.rawValue).sorted().joined(separator: ", "))")
                if configuration.metrics != previousConfiguration?.metrics {
                    await sampler.resetBaselines()
                }
                previousConfiguration = configuration
            }

            let snapshot: SystemMetricsSnapshot?
            if configuration.isEnabled, !configuration.metrics.isEmpty {
                snapshot = await sampler.sample(metrics: configuration.metrics)
            } else {
                await sampler.resetBaselines()
                snapshot = nil
            }
            guard !Task.isCancelled else { return }
            await onUpdate(configuration, snapshot)

            do {
                try await Task.sleep(for: .seconds(2))
            } catch {
                return
            }
        }
    }

    private static func readConfiguration() -> Configuration {
        CFPreferencesAppSynchronize(parentBundleIdentifier)
        let enabled = CFPreferencesCopyAppValue(
            "menuBarMonitoringEnabled" as CFString,
            parentBundleIdentifier
        ) as? Bool ?? true
        let storedMetrics = CFPreferencesCopyAppValue(
            "menuBarMonitoringMetrics" as CFString,
            parentBundleIdentifier
        ) as? [String] ?? MenuBarMetric.defaultMenuBarMetrics.map(\.rawValue)
        let selectedMetrics = Set(storedMetrics.compactMap(MenuBarMetric.init(rawValue:)))
        return Configuration(
            isEnabled: enabled,
            metrics: Set(displayOrder.filter { selectedMetrics.contains($0) })
        )
    }
}
