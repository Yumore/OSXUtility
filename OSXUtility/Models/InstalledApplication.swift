import Foundation

/// An application bundle found under /Applications and its MacPorts owner, if any.
struct InstalledApplication: Identifiable, Hashable {
    let path: String
    let name: String
    let bundleVersion: String?
    let portName: String?

    var id: String { path }
    var url: URL { URL(fileURLWithPath: path) }
}
