import Foundation

enum MenuBarMetric: String, CaseIterable, Identifiable, Hashable, Sendable {
    case cpu
    case gpu
    case memory
    case storage
    case sensor
    case fan
    case network

    static let defaultMenuBarMetrics: [MenuBarMetric] = [.cpu, .memory, .storage, .network]

    var id: String { rawValue }

    var title: String {
        switch self {
        case .cpu: "CPU Usage"
        case .gpu: "GPU Usage"
        case .memory: "Memory Usage"
        case .storage: "Disk Usage"
        case .sensor: "Temperature Sensors"
        case .fan: "Fan Speed"
        case .network: "Network Speed"
        }
    }

    var abbreviation: String {
        switch self {
        case .cpu: "CPU"
        case .gpu: "GPU"
        case .memory: "RAM"
        case .storage: "SSD"
        case .sensor: "SEN"
        case .fan: "RPM"
        case .network: "NET"
        }
    }
}
