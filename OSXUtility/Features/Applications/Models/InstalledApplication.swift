import Foundation

/// An application bundle found in a system or user Applications folder and its MacPorts owner, if any.
struct InstalledApplication: Identifiable, Hashable, Sendable {
    let path: String
    let name: String
    let bundleVersion: String?
    let portName: String?
    let bundleIdentifier: String?
    let buildVersion: String?
    let sparkleFeedURL: URL?
    let hasAppStoreReceipt: Bool

    var id: String { path }
    var url: URL { URL(fileURLWithPath: path) }
    var fileName: String { url.lastPathComponent.lowercased() }

    init(
        path: String,
        name: String,
        bundleVersion: String?,
        portName: String?,
        bundleIdentifier: String? = nil,
        buildVersion: String? = nil,
        sparkleFeedURL: URL? = nil,
        hasAppStoreReceipt: Bool = false
    ) {
        self.path = path
        self.name = name
        self.bundleVersion = bundleVersion
        self.portName = portName
        self.bundleIdentifier = bundleIdentifier
        self.buildVersion = buildVersion
        self.sparkleFeedURL = sparkleFeedURL
        self.hasAppStoreReceipt = hasAppStoreReceipt
    }
}
