import Foundation

struct ApplicationUninstallRecord: Codable, Hashable, Identifiable, Sendable {
    enum ItemKind: String, Codable, Sendable {
        case application
        case leftover
    }

    struct Item: Codable, Hashable, Identifiable, Sendable {
        let originalPath: String
        let trashedPath: String?
        let kind: ItemKind
        let displayName: String

        var id: String { originalPath }
    }

    let id: UUID
    let bundleIdentifier: String
    let applicationName: String
    let applicationVersion: String
    let uninstalledAt: Date
    var items: [Item]
}
