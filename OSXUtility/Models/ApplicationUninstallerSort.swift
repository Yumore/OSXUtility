import Foundation

enum ApplicationUninstallerSort: String, CaseIterable, Identifiable {
    case name = "Name"
    case size = "Size"
    case date = "Date"
    case developer = "Developer"

    var id: String { rawValue }

    func sorted(_ applications: [BeagleXManagedApp]) -> [BeagleXManagedApp] {
        switch self {
        case .name:
            applications.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
        case .size:
            applications.sorted {
                if $0.sizeBytes != $1.sizeBytes { return $0.sizeBytes > $1.sizeBytes }
                return $0.name.localizedStandardCompare($1.name) == .orderedAscending
            }
        case .date:
            applications.sorted {
                if $0.installDate != $1.installDate { return $0.installDate > $1.installDate }
                return $0.name.localizedStandardCompare($1.name) == .orderedAscending
            }
        case .developer:
            applications.sorted {
                if $0.developer != $1.developer {
                    return $0.developer.localizedStandardCompare($1.developer) == .orderedAscending
                }
                return $0.name.localizedStandardCompare($1.name) == .orderedAscending
            }
        }
    }
}
