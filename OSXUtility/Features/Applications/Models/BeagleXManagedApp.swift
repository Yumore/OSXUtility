import Foundation

struct BeagleXManagedApp: Identifiable, Hashable, Sendable {
    let bundleIdentifier: String
    let name: String
    let version: String
    let path: String
    let sizeBytes: Int64
    let residuals: [BeagleXAppResidual]
    var developer: String = ""
    var installDate: Date = .distantPast

    var id: String { bundleIdentifier }
    var leftoverPaths: [String] { residuals.map(\.path) }
    var isSystemApp: Bool {
        path.hasPrefix("/System/") || bundleIdentifier.hasPrefix("com.apple.")
    }
}
