import Combine
import Foundation

@MainActor
final class MenuBarStatusService: ObservableObject {
    enum MemoryLevel {
        case normal
        case warning
        case critical
    }

    struct Item: Identifiable {
        let metric: MenuBarMetric
        let value: String
        let uploadValue: String?
        let downloadValue: String?
        let memoryLevel: MemoryLevel
        let accessibilityValue: String

        var id: MenuBarMetric { metric }
    }

    @Published private(set) var items: [Item] = []
    @Published private(set) var accessibilitySummary = "System status. No metrics enabled."

    private let settings: MenuBarMonitoringSettings
    private let monitor: SystemMetricsMonitor
    private var updateSubscription: AnyCancellable?

    private static let displayOrder: [MenuBarMetric] = [
        .cpu, .memory, .storage, .network, .gpu, .sensor, .fan
    ]

    init(settings: MenuBarMonitoringSettings, monitor: SystemMetricsMonitor) {
        self.settings = settings
        self.monitor = monitor
        updateSubscription = Publishers.Merge(settings.objectWillChange, monitor.objectWillChange)
            .sink { [weak self] _ in
                Task { @MainActor [weak self] in self?.refresh() }
            }
        refresh()
    }

    private func refresh() {
        let snapshot = monitor.snapshot
        let enabledMetrics = settings.isEnabled ? settings.enabledMetrics : []
        items = Self.displayOrder.compactMap { metric in
            guard enabledMetrics.contains(metric) else { return nil }
            if metric == .network {
                let uploadValue = Self.compactRate(snapshot.networkUploadBytesPerSecond)
                let downloadValue = Self.compactRate(snapshot.networkDownloadBytesPerSecond)
                return Item(
                    metric: metric,
                    value: "",
                    uploadValue: uploadValue,
                    downloadValue: downloadValue,
                    memoryLevel: .normal,
                    accessibilityValue: "Upload \(uploadValue), download \(downloadValue)"
                )
            }

            let value = snapshot.value(for: metric)
            let memoryLevel: MemoryLevel
            if metric == .memory, let usage = snapshot.memoryUsage, usage >= 85 {
                memoryLevel = .critical
            } else if metric == .memory, let usage = snapshot.memoryUsage, usage >= 70 {
                memoryLevel = .warning
            } else {
                memoryLevel = .normal
            }
            return Item(
                metric: metric,
                value: value,
                uploadValue: nil,
                downloadValue: nil,
                memoryLevel: memoryLevel,
                accessibilityValue: value
            )
        }

        if items.isEmpty {
            accessibilitySummary = "System status. No metrics enabled."
        } else {
            let values = items.map { "\($0.metric.abbreviation) \($0.accessibilityValue)" }
            accessibilitySummary = "System status: \(values.joined(separator: ", "))"
        }
    }

    private static func compactRate(_ bytesPerSecond: Double?) -> String {
        guard let bytesPerSecond else { return "--" }
        let kilobytesPerSecond = max(0, bytesPerSecond) / 1_024
        if kilobytesPerSecond >= 1_024 {
            return String(format: "%.1fM", kilobytesPerSecond / 1_024)
        }
        return "\(Int(kilobytesPerSecond.rounded()))K"
    }
}
