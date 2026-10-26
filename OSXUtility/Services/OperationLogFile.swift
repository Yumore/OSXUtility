import Foundation
import OSLog

/// Appends operation logs away from the main thread and keeps a bounded history.
final class OperationLogFile: @unchecked Sendable {
    static let shared = OperationLogFile()

    let fileURL: URL

    private let queue = DispatchQueue(label: "com.yumore.OSXUtility.operation-log", qos: .utility)
    private let maximumFileSize: UInt64 = 10 * 1024 * 1024
    private var fileHandle: FileHandle?
    private var currentFileSize: UInt64 = 0

    private init() {
        fileURL = FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Logs/OSXUtility/operations.log")
    }

    func append(_ line: String) {
        queue.async { [weak self] in
            self?.write(line)
        }
    }

    func record(_ message: String) {
        queue.async { [weak self] in
            guard let self else { return }
            let timestamp = DateFormatter.localizedString(from: Date(), dateStyle: .none, timeStyle: .medium)
            self.write("[\(timestamp)] \(message)\n")
        }
    }

    func record(contentsOf messages: [String]) {
        guard !messages.isEmpty else { return }
        queue.async { [weak self] in
            guard let self else { return }
            for message in messages where !message.isEmpty {
                let timestamp = DateFormatter.localizedString(from: Date(), dateStyle: .none, timeStyle: .medium)
                self.write("[\(timestamp)] \(message)\n")
            }
        }
    }

    private func write(_ line: String) {
        let data = Data(line.utf8)
        do {
            try prepareFile(forIncomingBytes: UInt64(data.count))
            try fileHandle?.write(contentsOf: data)
            try fileHandle?.synchronize()
            currentFileSize += UInt64(data.count)
        } catch {
            Logger(subsystem: Bundle.main.bundleIdentifier ?? "com.yumore.OSXUtility", category: "OperationLogFile")
                .error("Unable to write operation log: \(error.localizedDescription, privacy: .public)")
        }
    }

    private func prepareFile(forIncomingBytes incomingBytes: UInt64) throws {
        if fileHandle == nil {
            let logDirectory = fileURL.deletingLastPathComponent()
            try FileManager.default.createDirectory(
                at: logDirectory,
                withIntermediateDirectories: true,
                attributes: [.posixPermissions: 0o700]
            )
            try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: logDirectory.path)
            if FileManager.default.fileExists(atPath: fileURL.path) {
                let attributes = try FileManager.default.attributesOfItem(atPath: fileURL.path)
                currentFileSize = (attributes[.size] as? NSNumber)?.uint64Value ?? 0
            } else {
                guard FileManager.default.createFile(
                    atPath: fileURL.path,
                    contents: nil,
                    attributes: [.posixPermissions: 0o600]
                ) else {
                    throw CocoaError(.fileWriteUnknown)
                }
                currentFileSize = 0
            }
            try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: fileURL.path)
        }

        if currentFileSize + incomingBytes > maximumFileSize {
            try rotateFile()
        }
        if fileHandle == nil {
            fileHandle = try FileHandle(forWritingTo: fileURL)
            try fileHandle?.seekToEnd()
        }
    }

    private func rotateFile() throws {
        try fileHandle?.close()
        fileHandle = nil

        let rotatedURL = fileURL.deletingLastPathComponent().appendingPathComponent("operations.1.log")
        if FileManager.default.fileExists(atPath: rotatedURL.path) {
            try FileManager.default.removeItem(at: rotatedURL)
        }
        if FileManager.default.fileExists(atPath: fileURL.path) {
            try FileManager.default.moveItem(at: fileURL, to: rotatedURL)
        }
        guard FileManager.default.createFile(
            atPath: fileURL.path,
            contents: nil,
            attributes: [.posixPermissions: 0o600]
        ) else {
            throw CocoaError(.fileWriteUnknown)
        }
        currentFileSize = 0
    }
}
