import Foundation

struct BeagleXCleanerItem: Identifiable, Hashable, Sendable {
    enum ScanEngine: String, Hashable, Sendable {
        case cache = "Cache"
        case mole = "Mole"
    }

    let id: String
    let name: String
    let path: String
    let folderPath: String
    let fileType: String
    let sizeBytes: Int64
    let modifiedDate: Date
    let engines: Set<ScanEngine>
    let caution: String?
}
