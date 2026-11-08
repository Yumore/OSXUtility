import Foundation

struct ApplicationCollection: Codable, Hashable, Identifiable, Sendable {
    let id: UUID
    var name: String
    var applicationKeys: Set<String>

    init(id: UUID = UUID(), name: String, applicationKeys: Set<String> = []) {
        self.id = id
        self.name = name
        self.applicationKeys = applicationKeys
    }
}
