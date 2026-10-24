import CryptoKit
import Foundation

struct BeagleXDiskScanner {
    struct TrashResult: Sendable {
        let movedPaths: [String]
        let failures: [String]
    }

    func largeFiles(in folders: [URL], minimumBytes: Int64) async -> [BeagleXLargeFile] {
        await Task.detached(priority: .utility) {
            folders.flatMap { folder in
                Self.enumerate(folder, minimumBytes: minimumBytes)
            }
            .sorted { $0.sizeBytes > $1.sizeBytes }
        }.value
    }

    func duplicates(in folders: [URL], minimumBytes: Int64 = 1_048_576) async -> [BeagleXDuplicateGroup] {
        await Task.detached(priority: .utility) {
            let entries = folders.flatMap { Self.enumerate($0, minimumBytes: minimumBytes) }
            return Self.duplicateGroups(from: entries)
        }.value
    }

    private static func duplicateGroups(from entries: [BeagleXLargeFile]) -> [BeagleXDuplicateGroup] {
        let sizedGroups = Dictionary(grouping: entries, by: \.sizeBytes).values.filter { $0.count > 1 }
        return sizedGroups.flatMap { candidates in
            let quickGroups = Dictionary(grouping: candidates) { quickHash(at: $0.path) ?? UUID().uuidString }
            return quickGroups.values.filter { $0.count > 1 }.flatMap { samePrefix in
                let fullGroups = Dictionary(grouping: samePrefix) { fullHash(at: $0.path) ?? UUID().uuidString }
                return fullGroups.compactMap { hash, files in
                    files.count > 1 ? BeagleXDuplicateGroup(hash: hash, files: files.sorted { $0.path < $1.path }) : nil
                }
            }
        }
        .sorted { $0.reclaimableBytes > $1.reclaimableBytes }
    }

    func moveToTrash(_ files: [BeagleXLargeFile]) async -> TrashResult {
        let paths = files.map(\.path)
        return await Task.detached(priority: .userInitiated) {
            var movedPaths: [String] = []
            var failures: [String] = []
            for path in paths {
                do {
                    try Self.moveToTrash(path: path)
                    movedPaths.append(path)
                } catch {
                    failures.append("\(path): \(error.localizedDescription)")
                }
            }
            return TrashResult(movedPaths: movedPaths, failures: failures)
        }.value
    }

    private static func moveToTrash(path: String) throws {
        let fileURL = URL(fileURLWithPath: path).standardizedFileURL
        guard !fileURL.path.hasPrefix("/System/"), !fileURL.path.hasPrefix("/usr/") else {
            throw CocoaError(.fileWriteNoPermission)
        }
        var resultingURL: NSURL?
        try FileManager.default.trashItem(at: fileURL, resultingItemURL: &resultingURL)
    }

    private static func enumerate(_ folder: URL, minimumBytes: Int64) -> [BeagleXLargeFile] {
        let keys: [URLResourceKey] = [.fileSizeKey, .contentModificationDateKey, .isRegularFileKey, .isPackageKey]
        guard let enumerator = FileManager.default.enumerator(
            at: folder,
            includingPropertiesForKeys: keys,
            options: [.skipsHiddenFiles, .skipsPackageDescendants]
        ) else { return [] }
        var files: [BeagleXLargeFile] = []
        for case let url as URL in enumerator {
            guard let values = try? url.resourceValues(forKeys: Set(keys)),
                  values.isRegularFile == true,
                  values.isPackage != true,
                  Int64(values.fileSize ?? 0) >= minimumBytes else { continue }
            files.append(BeagleXLargeFile(
                path: url.path,
                sizeBytes: Int64(values.fileSize ?? 0),
                modifiedDate: values.contentModificationDate ?? .distantPast
            ))
        }
        return files
    }

    private static func quickHash(at path: String) -> String? {
        guard let handle = FileHandle(forReadingAtPath: path) else { return nil }
        defer { try? handle.close() }
        guard let data = try? handle.read(upToCount: 4096) else { return nil }
        return SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
    }

    private static func fullHash(at path: String) -> String? {
        guard let handle = FileHandle(forReadingAtPath: path) else { return nil }
        defer { try? handle.close() }
        var hasher = SHA256()
        do {
            while let chunk = try handle.read(upToCount: 65_536), !chunk.isEmpty {
                hasher.update(data: chunk)
            }
            return hasher.finalize().map { String(format: "%02x", $0) }.joined()
        } catch {
            return nil
        }
    }
}
