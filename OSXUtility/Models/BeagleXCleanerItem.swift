import Foundation

struct BeagleXCleanerItem: Identifiable, Hashable {
    enum Category: String, CaseIterable, Identifiable {
        case developer = "Developer"
        case browser = "Browser"
        case media = "Media"
        case application = "Applications"

        var id: String { rawValue }
    }

    let id: String
    let name: String
    let category: Category
    let path: String
    let caution: String?
    var sizeBytes: Int64
}
