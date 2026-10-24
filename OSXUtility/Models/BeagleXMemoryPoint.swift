import Foundation

struct BeagleXMemoryPoint: Codable, Identifiable, Sendable {
    let date: Date
    let usedPercent: Double
    let freeBytes: UInt64
    let swapOutBytesPerSecond: Double

    var id: Date { date }
}
