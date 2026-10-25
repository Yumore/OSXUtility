import Foundation

struct ClamAVCommunityDatabaseManager: Sendable {
    private struct DatabaseFile: Sendable {
        let name: String
        let url: URL
        let maximumSize: Int
    }

    private static let activeDirectoryKey = "ClamAV.communityDatabaseDirectory"
    private static let sourceFiles = [
        DatabaseFile(
            name: "twinclams.ldb",
            url: URL(string: "https://raw.githubusercontent.com/splunk/twinclams/master/twinclams.ldb")!,
            maximumSize: 12 * 1_024 * 1_024
        ),
        DatabaseFile(
            name: "twinclams.hdb",
            url: URL(string: "https://raw.githubusercontent.com/splunk/twinclams/master/twinclams.hdb")!,
            maximumSize: 12 * 1_024 * 1_024
        ),
        DatabaseFile(
            name: "twinwave.ign2",
            url: URL(string: "https://raw.githubusercontent.com/splunk/twinclams/master/twinwave.ign2")!,
            maximumSize: 1 * 1_024 * 1_024
        )
    ]

    func activeDatabaseDirectory(under databaseRoot: URL) -> URL? {
        guard let path = UserDefaults.standard.string(forKey: Self.activeDirectoryKey) else { return nil }
        let directory = URL(fileURLWithPath: path, isDirectory: true).standardizedFileURL
        let versionsRoot = versionsDirectory(under: databaseRoot).standardizedFileURL
        guard directory.path.hasPrefix(versionsRoot.path + "/"),
              Self.hasSignatureFiles(in: directory) else {
            return nil
        }
        return directory
    }

    func update(using scannerPath: String, under databaseRoot: URL) async throws -> URL {
        let communityRoot = communityDirectory(under: databaseRoot)
        let versionsRoot = versionsDirectory(under: databaseRoot)
        let stagingDirectory = communityRoot.appendingPathComponent("staging-\(UUID().uuidString)", isDirectory: true)

        do {
            try FileManager.default.createDirectory(at: stagingDirectory, withIntermediateDirectories: true)
            for source in Self.sourceFiles {
                let data = try await download(source)
                try Self.validateContent(data, named: source.name)
                try data.write(to: stagingDirectory.appendingPathComponent(source.name), options: .atomic)
            }

            try await validateDatabase(at: stagingDirectory, using: scannerPath)
            try FileManager.default.createDirectory(at: versionsRoot, withIntermediateDirectories: true)

            let installedDirectory = versionsRoot.appendingPathComponent(UUID().uuidString, isDirectory: true)
            try FileManager.default.moveItem(at: stagingDirectory, to: installedDirectory)
            UserDefaults.standard.set(installedDirectory.path, forKey: Self.activeDirectoryKey)
            removeObsoleteVersions(in: versionsRoot, keeping: installedDirectory)
            return installedDirectory
        } catch {
            try? FileManager.default.removeItem(at: stagingDirectory)
            throw error
        }
    }

    func lastUpdatedAt(in directory: URL?) -> Date? {
        guard let directory,
              let files = try? FileManager.default.contentsOfDirectory(
                at: directory,
                includingPropertiesForKeys: [.contentModificationDateKey],
                options: [.skipsHiddenFiles]
              ) else {
            return nil
        }
        return files.compactMap { url in
            try? url.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate
        }.max()
    }

    private func download(_ source: DatabaseFile) async throws -> Data {
        var request = URLRequest(url: source.url)
        request.timeoutInterval = 45
        request.setValue("text/plain", forHTTPHeaderField: "Accept")

        let (bytes, response) = try await URLSession.shared.bytes(for: request)
        guard let httpResponse = response as? HTTPURLResponse,
              (200..<300).contains(httpResponse.statusCode) else {
            throw ClamAVCommunityDatabaseError.invalidResponse(source.name)
        }
        guard response.expectedContentLength <= Int64(source.maximumSize) || response.expectedContentLength < 0 else {
            throw ClamAVCommunityDatabaseError.invalidSize(source.name)
        }

        var data = Data()
        if response.expectedContentLength > 0 {
            data.reserveCapacity(Int(response.expectedContentLength))
        }
        for try await byte in bytes {
            guard data.count < source.maximumSize else {
                throw ClamAVCommunityDatabaseError.invalidSize(source.name)
            }
            data.append(byte)
        }
        guard !data.isEmpty else { throw ClamAVCommunityDatabaseError.invalidSize(source.name) }
        return data
    }

    private func validateDatabase(at directory: URL, using scannerPath: String) async throws {
        let result = await Task.detached(priority: .utility) {
            Self.runScanner(scannerPath: scannerPath, databaseDirectory: directory)
        }.value

        guard result.exitCode == 0 || result.exitCode == 1 else {
            let output = result.output.trimmingCharacters(in: .whitespacesAndNewlines)
            throw ClamAVCommunityDatabaseError.invalidDatabase(output.isEmpty ? "ClamAV rejected the downloaded signatures." : output)
        }
    }

    private func communityDirectory(under databaseRoot: URL) -> URL {
        databaseRoot.appendingPathComponent("CommunitySignatures", isDirectory: true)
    }

    private func versionsDirectory(under databaseRoot: URL) -> URL {
        communityDirectory(under: databaseRoot).appendingPathComponent("TwinClams", isDirectory: true)
    }

    private func removeObsoleteVersions(in root: URL, keeping activeDirectory: URL) {
        guard let entries = try? FileManager.default.contentsOfDirectory(
            at: root,
            includingPropertiesForKeys: [.contentModificationDateKey, .isDirectoryKey],
            options: [.skipsHiddenFiles]
        ) else {
            return
        }

        let directories = entries.filter { entry in
            (try? entry.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true
        }
        let recentDirectories = directories.sorted { first, second in
            let firstDate = (try? first.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .distantPast
            let secondDate = (try? second.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .distantPast
            return firstDate > secondDate
        }
        let retainedPaths = Set(
            ([activeDirectory] + Array(recentDirectories.filter { $0.standardizedFileURL != activeDirectory.standardizedFileURL }.prefix(2)))
                .map { $0.standardizedFileURL.path }
        )

        for entry in directories where !retainedPaths.contains(entry.standardizedFileURL.path) {
            try? FileManager.default.removeItem(at: entry)
        }
    }

    private static func validateContent(_ data: Data, named fileName: String) throws {
        guard let text = String(data: data, encoding: .utf8) else {
            throw ClamAVCommunityDatabaseError.invalidEncoding(fileName)
        }

        let signatureLines = text.components(separatedBy: .newlines).filter { line in
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            return !trimmed.isEmpty && !trimmed.hasPrefix("#")
        }
        guard !signatureLines.isEmpty else {
            throw ClamAVCommunityDatabaseError.emptyDatabase(fileName)
        }

        if fileName.hasSuffix(".ldb") {
            guard signatureLines.allSatisfy(isLogicalSignature) else {
                throw ClamAVCommunityDatabaseError.malformedDatabase(fileName)
            }
        } else if fileName.hasSuffix(".hdb") {
            guard signatureLines.allSatisfy(isHashSignature) else {
                throw ClamAVCommunityDatabaseError.malformedDatabase(fileName)
            }
        }
    }

    private static func isLogicalSignature(_ line: String) -> Bool {
        let fields = line.split(separator: ";", omittingEmptySubsequences: false)
        guard fields.count >= 4,
              !String(fields[0]).trimmingCharacters(in: .whitespaces).isEmpty,
              !String(fields[2]).trimmingCharacters(in: .whitespaces).isEmpty,
              fields.dropFirst(3).contains(where: {
                  !String($0).trimmingCharacters(in: .whitespaces).isEmpty
              }) else {
            return false
        }
        return true
    }

    private static func isHashSignature(_ line: String) -> Bool {
        let fields = line.split(separator: ":", omittingEmptySubsequences: false)
        guard fields.count >= 3,
              [32, 40, 64].contains(fields[0].count),
              fields[0].allSatisfy(\.isHexDigit),
              !String(fields[2]).trimmingCharacters(in: .whitespaces).isEmpty else {
            return false
        }
        return fields[1] == "*" || fields[1].allSatisfy(\.isNumber)
    }

    private static func hasSignatureFiles(in directory: URL) -> Bool {
        guard let files = try? FileManager.default.contentsOfDirectory(
            at: directory,
            includingPropertiesForKeys: nil,
            options: [.skipsHiddenFiles]
        ) else {
            return false
        }
        return files.contains { ["hdb", "ldb"].contains($0.pathExtension.lowercased()) }
    }

    private static func runScanner(scannerPath: String, databaseDirectory: URL) -> ClamAVValidationResult {
        let targetURL = FileManager.default.temporaryDirectory
            .appendingPathComponent("OSXUtility-ClamAV-validation-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: targetURL) }

        do {
            try Data().write(to: targetURL, options: .atomic)
        } catch {
            return ClamAVValidationResult(exitCode: 2, output: error.localizedDescription)
        }

        let process = Process()
        let outputPipe = Pipe()
        process.executableURL = URL(fileURLWithPath: scannerPath)
        process.arguments = ["--database=\(databaseDirectory.path)", "--no-summary", targetURL.path]
        process.standardOutput = outputPipe
        process.standardError = outputPipe

        do {
            try process.run()
            let output = outputPipe.fileHandleForReading.readDataToEndOfFile()
            process.waitUntilExit()
            return ClamAVValidationResult(
                exitCode: process.terminationStatus,
                output: String(data: output, encoding: .utf8) ?? ""
            )
        } catch {
            return ClamAVValidationResult(exitCode: 2, output: error.localizedDescription)
        }
    }
}

private struct ClamAVValidationResult: Sendable {
    let exitCode: Int32
    let output: String
}

private enum ClamAVCommunityDatabaseError: LocalizedError {
    case invalidResponse(String)
    case invalidSize(String)
    case invalidEncoding(String)
    case emptyDatabase(String)
    case malformedDatabase(String)
    case invalidDatabase(String)

    var errorDescription: String? {
        switch self {
        case .invalidResponse(let name): "The TwinClams server returned an invalid response for \(name)."
        case .invalidSize(let name): "The downloaded TwinClams file \(name) is empty or exceeds its size limit."
        case .invalidEncoding(let name): "The TwinClams file \(name) is not valid UTF-8 text."
        case .emptyDatabase(let name): "The TwinClams file \(name) contains no signatures."
        case .malformedDatabase(let name): "The TwinClams file \(name) has an unexpected signature format."
        case .invalidDatabase(let detail): "ClamAV rejected the TwinClams database: \(detail)"
        }
    }
}
