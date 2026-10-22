import Foundation

struct BeagleXDuplicateGroup: Identifiable {
    let hash: String
    let files: [BeagleXLargeFile]

    var id: String { hash }
    var sizeBytes: Int64 { files.first?.sizeBytes ?? 0 }
    var reclaimableBytes: Int64 { sizeBytes * Int64(max(0, files.count - 1)) }
}
