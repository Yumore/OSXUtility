import Foundation

struct BeagleXProcessHistoryPoint: Codable, Identifiable, Sendable {
    let date: Date
    let pid: Int32
    let name: String
    let memoryBytes: UInt64
    let cpuPercent: Double

    var id: String { "\(pid)-\(date.timeIntervalSince1970)" }
}
