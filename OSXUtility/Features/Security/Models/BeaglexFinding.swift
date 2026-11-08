import Foundation

struct BeaglexFinding: Identifiable, Equatable, Sendable {
    enum Category: String, CaseIterable, Identifiable, Sendable {
        case malware
        case launchItem
        case network
        case permission
        case rootkit
        case hiddenProcess
        case service
        case startupItem
        case hosts
        case driver

        var id: String { rawValue }

        var title: String {
            let key: String
            switch self {
            case .malware: key = "Malware"
            case .launchItem: key = "Launch Items"
            case .network: key = "Network Connections"
            case .permission: key = "Sensitive Permissions"
            case .rootkit: key = "Rootkit / Process Signals"
            case .hiddenProcess: key = "Hidden Process Check"
            case .service: key = "Services"
            case .startupItem: key = "Startup Items"
            case .hosts: key = "Hosts / DNS"
            case .driver: key = "Kernel & System Extensions"
            }
            return ApplicationLanguage.localizedString(key)
        }

        var icon: String {
            switch self {
            case .malware: return "ladybug.fill"
            case .launchItem: return "arrowshape.turn.up.right.circle"
            case .network: return "network"
            case .permission: return "lock.shield"
            case .rootkit: return "ant.fill"
            case .hiddenProcess: return "eye.slash"
            case .service: return "gearshape.2"
            case .startupItem: return "rectangle.stack.badge.play"
            case .hosts: return "globe"
            case .driver: return "cpu"
            }
        }
    }

    enum Severity: String, Sendable {
        case info
        case warning
        case critical

        var title: String {
            switch self {
            case .info: return ApplicationLanguage.localizedString("Info")
            case .warning: return ApplicationLanguage.localizedString("Review")
            case .critical: return ApplicationLanguage.localizedString("High risk")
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
