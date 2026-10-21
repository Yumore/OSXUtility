import Foundation

struct OSXStatsProcess: Identifiable, Sendable {
    let pid: Int32
    let name: String
    let memoryBytes: UInt64
    let cpuPercent: Double

    var id: Int32 { pid }
}
