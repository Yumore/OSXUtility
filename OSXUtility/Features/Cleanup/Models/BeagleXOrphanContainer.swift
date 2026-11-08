import Foundation

struct BeagleXOrphanContainer: Identifiable, Hashable, Sendable {
    let bundleIdentifier: String
    let path: String
    let sizeBytes: Int64
    let modifiedDate: Date

    var id: String { path }
    var safetyLevel: OSXClearRule.SafetyLevel { .manualReview }
}
