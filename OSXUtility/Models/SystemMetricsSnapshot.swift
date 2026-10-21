import Foundation

struct SystemMetricsSnapshot: Sendable {
    enum MemoryPressure: String, Sendable {
        case normal
        case warning
        case critical

        var title: String {
            switch self {
            case .normal: return "Normal"
            case .warning: return "Elevated"
            case .critical: return "Critical"
            }
        }
    }

    var cpuUsage: Double?
    var gpuUsage: Double?
    var memoryUsage: Double?
    var storageUsage: Double?
    var temperatureCelsius: Double?
    var fanSpeedRPM: Double?
    var networkUploadBytesPerSecond: Double?
    var networkDownloadBytesPerSecond: Double?
    var memoryTotalBytes: UInt64?
    var memoryUsedBytes: UInt64?
    var memoryFreeBytes: UInt64?
    var memoryActiveBytes: UInt64?
    var memoryWiredBytes: UInt64?
    var memoryCompressedBytes: UInt64?
    var memoryPressure: MemoryPressure?
    var swapInBytesPerSecond: Double?
    var swapOutBytesPerSecond: Double?

    var memoryUsedPercent: Double? {
        guard let total = memoryTotalBytes, total > 0,
              let used = memoryUsedBytes else { return nil }
        return min(100, Double(used) / Double(total) * 100)
    }

    func value(for metric: MenuBarMetric) -> String {
        switch metric {
        case .cpu: percentage(cpuUsage)
        case .gpu: percentage(gpuUsage)
        case .memory: percentage(memoryUsage)
        case .storage: percentage(storageUsage)
        case .sensor: temperatureCelsius.map { "\(Int($0.rounded()))°C" } ?? "--"
        case .fan: fanSpeedRPM.map { "\(Int($0.rounded()))" } ?? "--"
        case .network: ""
        }
    }

    var networkUploadText: String {
        rateText(networkUploadBytesPerSecond)
    }

    var networkDownloadText: String {
        rateText(networkDownloadBytesPerSecond)
    }

    private func percentage(_ value: Double?) -> String {
        value.map { "\(Int($0.rounded()))%" } ?? "--"
    }

    private func rateText(_ bytesPerSecond: Double?) -> String {
        guard let bytesPerSecond else { return "-- K/s" }
        return String(format: "%.1f K/s", bytesPerSecond / 1_024)
    }
}
