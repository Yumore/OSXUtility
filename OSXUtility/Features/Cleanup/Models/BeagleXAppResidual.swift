import Foundation

struct BeagleXAppResidual: Identifiable, Hashable, Sendable {
    let name: String
    let path: String
    let explanation: String
    let safetyLevel: OSXClearRule.SafetyLevel
    let sizeBytes: Int64
    let modifiedDate: Date

    var id: String { path }
}
