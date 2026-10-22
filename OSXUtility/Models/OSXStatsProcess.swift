import Foundation

struct OSXStatsProcess: Identifiable, Sendable {
    let pid: Int32
    let name: String
    let memoryBytes: UInt64
    let cpuPercent: Double
    let user: String
    let elapsedSeconds: Int

    var id: Int32 { pid }
}
