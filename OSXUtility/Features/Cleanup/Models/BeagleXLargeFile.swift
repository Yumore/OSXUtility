import Foundation

struct BeagleXLargeFile: Identifiable, Hashable, Sendable {
    let path: String
    let sizeBytes: Int64
    let modifiedDate: Date

    var id: String { path }
    var name: String { URL(fileURLWithPath: path).lastPathComponent }
}
