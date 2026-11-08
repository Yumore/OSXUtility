import Foundation

enum ApplicationUpdateSource: String, CaseIterable, Identifiable, Sendable {
    case macPorts
    case homebrew
    case sparkle
    case appStore

    var id: String { rawValue }

    var title: String {
        switch self {
        case .macPorts: return "MacPorts"
        case .homebrew: return "Homebrew Cask"
        case .sparkle: return "Sparkle"
        case .appStore: return "App Store"
        }
    }

    var symbol: String {
        switch self {
        case .macPorts: return "shippingbox.fill"
        case .homebrew: return "mug.fill"
        case .sparkle: return "sparkles"
        case .appStore: return "bag.fill"
        }
    }
}

enum ApplicationUpdateStatus: String, Sendable {
    case available
    case current
    case failed
}

struct ApplicationUpdateResult: Hashable, Sendable {
    let source: ApplicationUpdateSource
    let status: ApplicationUpdateStatus
    let installedVersion: String?
    let latestVersion: String?
    let updateURL: URL?
    let downloadURL: URL?
    let archiveSignature: String?
    let archiveLength: Int64?
    let caskToken: String?
    let message: String

    var isAvailable: Bool { status == .available }

    static func macPorts(_ port: Port) -> ApplicationUpdateResult {
        ApplicationUpdateResult(
            source: .macPorts,
            status: .available,
            installedVersion: port.installedVersion,
            latestVersion: port.version,
            updateURL: nil,
            downloadURL: nil,
            archiveSignature: nil,
            archiveLength: nil,
            caskToken: nil,
            message: "Available through MacPorts"
        )
    }
}
