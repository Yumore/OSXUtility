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
            switch self {
            case .malware: return "Malware"
            case .launchItem: return "Launch Items"
            case .network: return "Network Connections"
            case .permission: return "Sensitive Permissions"
            case .rootkit: return "Rootkit / Process Signals"
            case .hiddenProcess: return "Hidden Process Check"
            case .service: return "Services"
            case .startupItem: return "Startup Items"
            case .hosts: return "Hosts / DNS"
            case .driver: return "Kernel & System Extensions"
            }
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
