import Foundation

struct OSXMotrixDownloadTask: Identifiable, Equatable, Sendable {
    let id: String
    let name: String
    let status: String
    let totalLength: Int64
    let completedLength: Int64
    let downloadSpeed: Int64
    let uploadSpeed: Int64
    let directory: String
    let source: String
    let errorMessage: String?

    var progress: Double? {
        guard totalLength > 0 else { return nil }
        return min(1, max(0, Double(completedLength) / Double(totalLength)))
    }

    var canPause: Bool {
        status == "active" || status == "waiting"
    }

    var canResume: Bool {
        status == "paused"
    }

    var isActive: Bool {
        status == "active" || status == "waiting"
    }
}
