import Foundation

struct OSXClearRule: Hashable, Sendable {
    enum Category: String, CaseIterable, Hashable, Sendable {
        case applicationCache = "Application Cache"
        case browserCache = "Browser Cache"
        case developerCache = "Developer Cache"
        case packageCache = "Package Cache"
        case logs = "Logs"
        case downloads = "Downloads"
    }

    enum SafetyLevel: Int, CaseIterable, Hashable, Comparable, Sendable {
        case safe
        case caution
        case manualReview

        var title: String {
            switch self {
            case .safe: "Safe cache"
            case .caution: "Review first"
            case .manualReview: "Manual review"
            }
        }

        static func < (lhs: SafetyLevel, rhs: SafetyLevel) -> Bool {
            lhs.rawValue < rhs.rawValue
        }
    }

    enum Module: String, Hashable, Sendable {
        case adieu
        case macAegis
        case aiMacCleaner

        var title: String {
            switch self {
            case .adieu: "Adieu"
            case .macAegis: "MacAegis"
            case .aiMacCleaner: "AIMacCleaner"
            }
        }
    }

    let id: String
    let name: String
    let pathPattern: String
    let category: Category
    let safetyLevel: SafetyLevel
    let module: Module
    let caution: String?

    init(
        id: String,
        name: String,
        pathPattern: String,
        category: Category,
        safetyLevel: SafetyLevel = .safe,
        module: Module,
        caution: String? = nil
    ) {
        self.id = id
        self.name = name
        self.pathPattern = pathPattern
        self.category = category
        self.safetyLevel = safetyLevel
        self.module = module
        self.caution = caution
    }
}
