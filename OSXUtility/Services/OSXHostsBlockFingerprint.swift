import CryptoKit
import Foundation

enum OSXHostsBlockFingerprint {
    static let userDefaultsKey = "OSXHosts.managedBlockSHA256"

    static func make(for content: String) -> String {
        SHA256.hash(data: Data(content.utf8))
            .map { String(format: "%02x", $0) }
            .joined()
    }
}
