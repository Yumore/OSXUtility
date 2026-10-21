import Foundation

struct SystemMetricsSnapshot: Sendable {
    var cpuUsage: Double?
    var gpuUsage: Double?
    var memoryUsage: Double?
    var storageUsage: Double?
    var temperatureCelsius: Double?
    var fanSpeedRPM: Double?
    var networkUploadBytesPerSecond: Double?
    var networkDownloadBytesPerSecond: Double?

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
