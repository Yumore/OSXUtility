import Foundation

struct BeaglexFinding: Identifiable, Equatable, Sendable {
    enum Category: String, CaseIterable, Identifiable, Sendable {
        case malware
        case launchItem
        case network
        case permission

        var id: String { rawValue }

        var title: String {
            switch self {
            case .malware: return "Malware"
            case .launchItem: return "Launch Items"
            case .network: return "Network Connections"
            case .permission: return "Sensitive Permissions"
            }
        }

        var icon: String {
            switch self {
            case .malware: return "ladybug.fill"
            case .launchItem: return "arrowshape.turn.up.right.circle"
            case .network: return "network"
            case .permission: return "lock.shield"
            }
        }
    }

    enum Severity: String, Sendable {
        case info
        case warning
        case critical

        var title: String {
            switch self {
            case .info: return "Info"
            case .warning: return "Review"
            case .critical: return "High risk"
            }
        }
    }

    let id: UUID
    let category: Category
    let severity: Severity
    let title: String
    let detail: String
    let path: String?

    init(category: Category, severity: Severity, title: String, detail: String, path: String? = nil) {
        self.id = UUID()
        self.category = category
        self.severity = severity
        self.title = title
        self.detail = detail
        self.path = path
    }
}
