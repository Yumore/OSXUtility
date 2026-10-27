import Foundation
import OSLog

actor MenuBarAgentLog {
    static let shared = MenuBarAgentLog()

    private let fileURL = FileManager.default.homeDirectoryForCurrentUser
        .appendingPathComponent("Library/Logs/OSXUtility/menu-bar-agent.log")
    private let maximumFileSize: UInt64 = 2 * 1_024 * 1_024
    private let logger = Logger(subsystem: "com.yumore.OSXUtility", category: "MenuBarAgent")

    func record(_ message: String) {
        let timestamp = DateFormatter.localizedString(from: Date(), dateStyle: .none, timeStyle: .medium)
        let line = "[\(timestamp)] \(message)\n"
        logger.info("\(message, privacy: .public)")
        let data = Data(line.utf8)

        do {
            let directory = fileURL.deletingLastPathComponent()
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: directory.path)
            if FileManager.default.fileExists(atPath: fileURL.path) {
                let attributes = try FileManager.default.attributesOfItem(atPath: fileURL.path)
                let currentSize = (attributes[.size] as? NSNumber)?.uint64Value ?? 0
                if currentSize + UInt64(data.count) > maximumFileSize {
                    let archivedURL = directory.appendingPathComponent("menu-bar-agent.1.log")
                    if FileManager.default.fileExists(atPath: archivedURL.path) {
                        try FileManager.default.removeItem(at: archivedURL)
                    }
                    try FileManager.default.moveItem(at: fileURL, to: archivedURL)
                }
            }
            if !FileManager.default.fileExists(atPath: fileURL.path) {
                FileManager.default.createFile(
                    atPath: fileURL.path,
                    contents: nil,
                    attributes: [.posixPermissions: 0o600]
                )
            }
            try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: fileURL.path)
            let handle = try FileHandle(forWritingTo: fileURL)
            defer { try? handle.close() }
            try handle.seekToEnd()
            try handle.write(contentsOf: data)
        } catch {
            logger.error("写入服务日志失败：\(error.localizedDescription, privacy: .public)")
        }
    }
}
