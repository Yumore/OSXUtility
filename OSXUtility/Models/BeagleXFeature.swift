import Foundation

enum BeagleXFeature: String, CaseIterable, Identifiable {
    case monitoring = "Memory Monitor"
    case automation = "Smart Automation"
    case security = "Security Scanner"
    case cacheCleaner = "Cache Cleaner"
    case largeFiles = "Large Files"
    case uninstaller = "App Uninstaller"
    case launchItems = "Launch Items"
    case settings = "Settings"

    var id: String { rawValue }

    var icon: String {
        switch self {
        case .monitoring: "memorychip"
        case .automation: "waveform.path.ecg"
        case .security: "shield.lefthalf.filled"
        case .cacheCleaner: "sparkles"
        case .largeFiles: "externaldrive"
        case .uninstaller: "app.badge"
        case .launchItems: "power"
        case .settings: "gearshape"
        }
    }
}
