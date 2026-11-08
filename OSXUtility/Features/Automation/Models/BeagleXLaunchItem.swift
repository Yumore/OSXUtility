import Foundation

struct BeagleXLaunchItem: Identifiable, Hashable {
    enum Kind: String {
        case userAgent = "User Agent"
        case systemAgent = "System Agent"
        case systemDaemon = "System Daemon"
        case loginItem = "Login Item"
    }

    let label: String
    let path: String
    let kind: Kind
    let isDisabled: Bool

    var id: String { path }
}
