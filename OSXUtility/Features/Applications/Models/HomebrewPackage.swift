import Foundation

struct HomebrewPackage: Hashable, Identifiable, Sendable {
    enum Kind: String, CaseIterable, Identifiable, Sendable {
        case cask = "Cask"
        case formula = "Formula"

        var id: String { rawValue }
    }

    let name: String
    let version: String
    let kind: Kind

    var id: String { "\(kind.rawValue):\(name)" }
}
