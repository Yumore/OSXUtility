import Foundation

/// Represents a MacPorts port
struct Port: Identifiable, Hashable, Equatable, Sendable {
    let id: String
    let name: String
    var version: String
    let summary: String
    let categories: [String]
    var isInstalled: Bool
    var installedVersion: String?
    var hasUpdate: Bool
    var isSelected: Bool
    
    init(
        name: String,
        version: String = "",
        summary: String = "",
        categories: [String] = [],
        isInstalled: Bool = false,
        installedVersion: String? = nil,
        hasUpdate: Bool = false,
        isSelected: Bool = false
    ) {
        self.id = name
        self.name = name
        self.version = version
        self.summary = summary
        self.categories = categories
        self.isInstalled = isInstalled
        self.installedVersion = installedVersion
        self.hasUpdate = hasUpdate
        self.isSelected = isSelected
    }
    

}

/// Represents the state of a port operation
enum PortOperationState: Equatable {
    case idle
    case searching
    case installing(portName: String)
    case uninstalling(portName: String)
    case updating(portName: String)
    case syncing
    case checkingUpdates
    case error(message: String)
    
    var isLoading: Bool {
        switch self {
        case .idle, .error:
            return false
        default:
            return true
        }
    }
    
    var statusMessage: String {
        switch self {
        case .idle:
            return "Ready"
        case .searching:
            return "Searching..."
        case .installing(let name):
            return "Installing \(name)..."
        case .uninstalling(let name):
            return "Uninstalling \(name)..."
        case .updating(let name):
            return "Updating \(name)..."
        case .syncing:
            return "Syncing port tree..."
        case .checkingUpdates:
            return "Checking for updates..."
        case .error(let message):
            return "Error: \(message)"
        }
    }
}

/// Categories for filtering ports
enum PortCategory: String, CaseIterable, Identifiable {
    case all = "All"
    case devel = "devel"
    case net = "net"
    case python = "python"
    case ruby = "ruby"
    case perl = "perl"
    case java = "java"
    case databases = "databases"
    case www = "www"
    case graphics = "graphics"
    case audio = "audio"
    case video = "video"
    case security = "security"
    case sysutils = "sysutils"
    case textproc = "textproc"
    case editors = "editors"
    
    var id: String { rawValue }

    static func localizedName(for identifier: String) -> String {
        guard let category = allCases.first(where: {
            $0.rawValue.caseInsensitiveCompare(identifier) == .orderedSame
        }) else { return identifier }
        return category.displayName
    }
    
    var displayName: String {
        switch self {
        case .all: return ApplicationLanguage.localizedString("All Categories")
        case .devel: return ApplicationLanguage.localizedString("Development")
        case .net: return ApplicationLanguage.localizedString("Networking")
        case .python: return ApplicationLanguage.localizedString("Python")
        case .ruby: return ApplicationLanguage.localizedString("Ruby")
        case .perl: return ApplicationLanguage.localizedString("Perl")
        case .java: return ApplicationLanguage.localizedString("Java")
        case .databases: return ApplicationLanguage.localizedString("Databases")
        case .www: return ApplicationLanguage.localizedString("Web")
        case .graphics: return ApplicationLanguage.localizedString("Graphics")
        case .audio: return ApplicationLanguage.localizedString("Audio")
        case .video: return ApplicationLanguage.localizedString("Video")
        case .security: return ApplicationLanguage.localizedString("Security")
        case .sysutils: return ApplicationLanguage.localizedString("System Utilities")
        case .textproc: return ApplicationLanguage.localizedString("Text Processing")
        case .editors: return ApplicationLanguage.localizedString("Editors")
        }
    }
    
    var icon: String {
        switch self {
        case .all: return "square.grid.2x2"
        case .devel: return "hammer"
        case .net: return "network"
        case .python: return "chevron.left.forwardslash.chevron.right"
        case .ruby: return "diamond"
        case .perl: return "p.circle.fill"
        case .java: return "cup.and.saucer"
        case .databases: return "cylinder"
        case .www: return "globe"
        case .graphics: return "paintpalette"
        case .audio: return "speaker.wave.3"
        case .video: return "film"
        case .security: return "lock.shield"
        case .sysutils: return "gearshape.2"
        case .textproc: return "doc.text"
        case .editors: return "pencil.and.outline"
        }
    }
}

/// Sidebar navigation items
enum NavigationItem: String, CaseIterable, Identifiable {
    case applications = "Applications"
    case osxClam = "OSXClam"
    case osxClear = "OSXClear"
    case osxUnzip = "OSXUnzip"
    case osxSnap = "OSXSnap"
    case osxHosts = "OSXHosts"
    case osxMotrix = "OSXMotrix"
    case osxStats = "OSXStats"
    case smartAutomation = "Automation"
    case launchItems = "OSXLaunch"
    
    var id: String { rawValue }

    static let utilityItems: [NavigationItem] = [
        .osxClam,
        .osxClear,
        .osxUnzip,
        .osxSnap,
        .osxHosts,
        .osxMotrix,
        .osxStats,
        .smartAutomation,
        .launchItems
    ]
    
    var icon: String {
        switch self {
        case .applications: return "app.badge"
        case .osxClam: return "shield.lefthalf.filled"
        case .osxClear: return "sparkles"
        case .osxUnzip: return "archivebox"
        case .osxSnap: return "pin"
        case .osxHosts: return "network"
        case .osxMotrix: return "arrow.down.circle"
        case .osxStats: return "chart.xyaxis.line"
        case .smartAutomation: return "waveform.path.ecg"
        case .launchItems: return "power"
        }
    }

}
