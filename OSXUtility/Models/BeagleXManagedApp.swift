import Foundation

struct BeagleXManagedApp: Identifiable, Hashable {
    let bundleIdentifier: String
    let name: String
    let version: String
    let path: String
    let sizeBytes: Int64
    let leftoverPaths: [String]

    var id: String { bundleIdentifier }
    var isSystemApp: Bool {
        path.hasPrefix("/System/") || bundleIdentifier.hasPrefix("com.apple.")
    }
}
