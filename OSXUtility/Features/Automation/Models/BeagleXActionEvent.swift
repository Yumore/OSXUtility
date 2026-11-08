import Foundation

struct BeagleXActionEvent: Codable, Identifiable, Sendable {
    let id: UUID
    let date: Date
    let action: String
    let target: String
    let detail: String

    init(action: String, target: String, detail: String, date: Date = Date()) {
        id = UUID()
        self.date = date
        self.action = action
        self.target = target
        self.detail = detail
    }
}
