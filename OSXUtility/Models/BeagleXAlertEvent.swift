import Foundation

struct BeagleXAlertEvent: Codable, Identifiable, Sendable {
    enum Level: String, Codable, CaseIterable, Sendable {
        case warning
        case critical
        case emergency

        var title: String { rawValue.capitalized }
    }

    let id: UUID
    let date: Date
    let level: Level
    let message: String

    init(level: Level, message: String, date: Date = Date()) {
        self.id = UUID()
        self.date = date
        self.level = level
        self.message = message
    }
}
