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
        case .cpu: "CPU 使用率"
        case .gpu: "GPU 使用率"
        case .memory: "内存使用率"
        case .storage: "磁盘空间占用"
        case .sensor: "温度传感器"
        case .fan: "风扇转速"
        case .network: "网络速率"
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
