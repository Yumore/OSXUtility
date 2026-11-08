import Foundation

struct BeagleXOrphanFile: Hashable, Identifiable, Sendable {
    let bundleIdentifier: String
    let name: String
    let path: String
    let category: String
    let sizeBytes: Int64
    let modifiedDate: Date

    var id: String { path }
}
