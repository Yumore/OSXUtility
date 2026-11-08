import Foundation

struct FinderUninstallRequest: Equatable, Identifiable, Sendable {
    let id: UUID
    let applicationPaths: [String]

    init(id: UUID = UUID(), applicationPaths: [String]) {
        self.id = id
        self.applicationPaths = applicationPaths
    }
}
