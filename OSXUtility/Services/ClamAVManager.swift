import Combine
import Foundation

private struct ClamAVCommandResult: Sendable {
    let exitCode: Int32
    let output: String
}

private struct ClamAVSignatureStatus: Sendable {
    let officialPath: URL?
    let officialUpdatedAt: Date?
    let communityPath: URL?
    let communityUpdatedAt: Date?
}

private struct ClamAVStatusSnapshot: Sendable {
    let scannerPath: String?
    let updaterPath: String?
    let signatureStatus: ClamAVSignatureStatus
}

private enum ClamAVStatusLoader {
    static func load(databaseRoot: URL) -> ClamAVStatusSnapshot {
        let scannerPath = findExecutable(named: "clamscan")
        let updaterPath = findExecutable(named: "freshclam")
        return ClamAVStatusSnapshot(
            scannerPath: scannerPath,
            updaterPath: updaterPath,
            signatureStatus: signatureStatus(databaseRoot: databaseRoot)
        )
    }

    static func signatureStatus(databaseRoot: URL) -> ClamAVSignatureStatus {
        let searchDirectories = [
            databaseRoot,
            URL(fileURLWithPath: "/opt/local/share/clamav", isDirectory: true),
            URL(fileURLWithPath: "/opt/homebrew/var/lib/clamav", isDirectory: true),
            URL(fileURLWithPath: "/usr/local/var/lib/clamav", isDirectory: true),
            URL(fileURLWithPath: "/usr/local/share/clamav", isDirectory: true),
            URL(fileURLWithPath: "/usr/local/clamav/share/clamav", isDirectory: true)
        ]
        let officialPath = searchDirectories.first { !signatureFiles(in: $0).isEmpty }
        let officialUpdatedAt = officialPath
            .flatMap { signatureFiles(in: $0).compactMap(modificationDate(of:)).max() }
        let communityPath = ClamAVCommunityDatabaseManager().activeDatabaseDirectory(under: databaseRoot)
        let communityUpdatedAt = ClamAVCommunityDatabaseManager().lastUpdatedAt(in: communityPath)
        return ClamAVSignatureStatus(
            officialPath: officialPath,
            officialUpdatedAt: officialUpdatedAt,
            communityPath: communityPath,
            communityUpdatedAt: communityUpdatedAt
        )
    }

    static func writeFreshClamConfiguration(to url: URL, databaseDirectory: URL) throws {
        let contents = """
        DatabaseDirectory \(databaseDirectory.path)
        DatabaseMirror database.clamav.net
        Checks 1
        """
        try contents.write(to: url, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
    }

    private static func findExecutable(named name: String) -> String? {
        let standardDirectories = [
            "/opt/local/bin",
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/usr/local/clamav/bin"
        ]
        let pathDirectories = ProcessInfo.processInfo.environment["PATH"]?
            .split(separator: ":")
            .map(String.init) ?? []

        for directory in standardDirectories + pathDirectories {
            let path = URL(fileURLWithPath: directory, isDirectory: true)
                .appendingPathComponent(name)
                .path
            if FileManager.default.isExecutableFile(atPath: path) {
                return path
            }
        }
        return nil
    }

    private static func signatureFiles(in directory: URL) -> [URL] {
        guard let contents = try? FileManager.default.contentsOfDirectory(
            at: directory,
            includingPropertiesForKeys: [.contentModificationDateKey],
            options: [.skipsHiddenFiles]
        ) else {
            return []
        }
        return contents.filter { ["cvd", "cld"].contains($0.pathExtension.lowercased()) }
    }

    private static func modificationDate(of url: URL) -> Date? {
        try? url.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate
    }
}

@MainActor
final class ClamAVManager: ObservableObject {
    @Published private(set) var scannerPath: String?
    @Published private(set) var updaterPath: String?
    @Published private(set) var scannerVersion: String?
    @Published private(set) var signatureDatabasePath: URL?
    @Published private(set) var signatureDatabaseUpdatedAt: Date?
    @Published private(set) var communitySignatureDatabasePath: URL?
    @Published private(set) var communitySignatureDatabaseUpdatedAt: Date?
    @Published private(set) var isRefreshing = false
    @Published private(set) var isUpdatingSignatures = false
    @Published private(set) var isScanning = false
    @Published private(set) var resultMessage: String?
    @Published private(set) var detectedFiles: [(path: String, threat: String)] = []
    @Published private(set) var operationOutput = ""
    @Published private(set) var operationError: String?

    var isInstalled: Bool { scannerPath != nil }
    var hasOfficialSignatures: Bool { signatureDatabasePath != nil }
    var hasCommunitySignatures: Bool { communitySignatureDatabasePath != nil }
    var hasSignatures: Bool { hasOfficialSignatures || hasCommunitySignatures }

    private let communityDatabaseManager = ClamAVCommunityDatabaseManager()

    private var managedDatabaseDirectory: URL {
        FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/ClamAV", isDirectory: true)
    }

    func refreshStatus() async {
        guard !isRefreshing else { return }
        isRefreshing = true
        defer { isRefreshing = false }

        let databaseRoot = managedDatabaseDirectory
        let snapshot = await Task.detached(priority: .utility) {
            ClamAVStatusLoader.load(databaseRoot: databaseRoot)
        }.value
        scannerPath = snapshot.scannerPath
        updaterPath = snapshot.updaterPath
        applySignatureStatus(snapshot.signatureStatus)

        guard let scannerPath else {
            scannerVersion = nil
            return
        }

        do {
            let result = try await runCommand(executablePath: scannerPath, arguments: ["--version"])
            scannerVersion = result.exitCode == 0 ? result.output.trimmingCharacters(in: .whitespacesAndNewlines) : nil
        } catch {
            scannerVersion = nil
        }
    }

    func updateSignatures() async {
        guard !isUpdatingSignatures else { return }
        isUpdatingSignatures = true
        resultMessage = nil
        operationError = nil
        operationOutput = ""
        defer { isUpdatingSignatures = false }

        var updatedSources: [String] = []
        var failures: [String] = []
        var outputSections: [String] = []

        if let updaterPath {
            do {
                let databaseRoot = managedDatabaseDirectory
                let configURL = databaseRoot.appendingPathComponent("freshclam.conf")
                try await Task.detached(priority: .utility) {
                    try FileManager.default.createDirectory(at: databaseRoot, withIntermediateDirectories: true)
                    try ClamAVStatusLoader.writeFreshClamConfiguration(
                        to: configURL,
                        databaseDirectory: databaseRoot
                    )
                }.value

                let result = try await runCommand(
                    executablePath: updaterPath,
                    arguments: ["--config-file=\(configURL.path)"]
                )
                if !result.output.isEmpty {
                    outputSections.append("Official ClamAV signatures:\n\(result.output)")
                }

                if result.exitCode == 0 {
                    await refreshSignatureDatabaseStatus()
                    if hasOfficialSignatures {
                        updatedSources.append("Official ClamAV")
                    } else {
                        failures.append("FreshClam completed, but no official database files were found")
                    }
                } else {
                    failures.append("FreshClam exited with code \(result.exitCode)")
                }
            } catch {
                failures.append("Official ClamAV update failed: \(error.localizedDescription)")
            }
        } else {
            failures.append("FreshClam was not found; official signatures could not be updated")
        }

        if let scannerPath {
            do {
                _ = try await communityDatabaseManager.update(using: scannerPath, under: managedDatabaseDirectory)
                await refreshSignatureDatabaseStatus()
                updatedSources.append("TwinClams open-source community signatures")
                outputSections.append("TwinClams community signatures were downloaded and validated by ClamAV.")
            } catch {
                failures.append("TwinClams update failed: \(error.localizedDescription)")
            }
        } else {
            failures.append("ClamAV was not found; TwinClams signatures could not be validated")
        }

        await refreshStatus()
        let combinedOutput = outputSections.joined(separator: "\n\n")
        operationOutput = await Task.detached(priority: .utility) {
            Self.trimOutput(combinedOutput)
        }.value

        if !updatedSources.isEmpty {
            resultMessage = "Updated: \(updatedSources.joined(separator: " and "))."
        }
        if !failures.isEmpty {
            let message = failures.joined(separator: ". ") + "."
            if updatedSources.isEmpty {
                operationError = message
            } else {
                operationError = "Some sources were not updated. \(message)"
            }
        }
    }

    func scan(_ targets: [URL]) async {
        detectedFiles = []
        guard let scannerPath else {
            operationError = "ClamAV was not found. Install the ClamAV engine first."
            return
        }
        let databaseDirectories = [signatureDatabasePath, communitySignatureDatabasePath].compactMap { $0 }
        guard !databaseDirectories.isEmpty else {
            operationError = "No virus signatures were found. Update signatures before scanning."
            return
        }
        guard !targets.isEmpty else { return }

        isScanning = true
        resultMessage = nil
        operationError = nil
        operationOutput = ""
        defer { isScanning = false }

        let databaseArguments = databaseDirectories.map { "--database=\($0.path)" }
        let arguments = [
            "--recursive",
            "--infected"
        ] + databaseArguments + targets.map(\.path)

        do {
            let result = try await runCommand(executablePath: scannerPath, arguments: arguments)
            let parsedResult = await Task.detached(priority: .utility) {
                (Self.trimOutput(result.output), Self.parseDetections(from: result.output))
            }.value
            operationOutput = parsedResult.0
            detectedFiles = parsedResult.1

            switch result.exitCode {
            case 0:
                resultMessage = "Scan complete. No threats found."
            case 1:
                resultMessage = "Scan complete. ClamAV reported a detection."
            default:
                operationError = "ClamScan exited with code \(result.exitCode). Check the output below."
            }
            await refreshSignatureDatabaseStatus()
        } catch {
            operationError = error.localizedDescription
        }
    }

    private func refreshSignatureDatabaseStatus() async {
        let databaseRoot = managedDatabaseDirectory
        let status = await Task.detached(priority: .utility) {
            ClamAVStatusLoader.signatureStatus(databaseRoot: databaseRoot)
        }.value
        applySignatureStatus(status)
    }

    private func applySignatureStatus(_ status: ClamAVSignatureStatus) {
        signatureDatabasePath = status.officialPath
        signatureDatabaseUpdatedAt = status.officialUpdatedAt
        communitySignatureDatabasePath = status.communityPath
        communitySignatureDatabaseUpdatedAt = status.communityUpdatedAt
    }

    private func runCommand(executablePath: String, arguments: [String]) async throws -> ClamAVCommandResult {
        try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                let process = Process()
                let outputPipe = Pipe()
                process.executableURL = URL(fileURLWithPath: executablePath)
                process.arguments = arguments
                process.standardOutput = outputPipe
                process.standardError = outputPipe

                do {
                    try process.run()
                    let outputData = outputPipe.fileHandleForReading.readDataToEndOfFile()
                    process.waitUntilExit()
                    let output = String(data: outputData, encoding: .utf8) ?? ""
                    continuation.resume(returning: ClamAVCommandResult(exitCode: process.terminationStatus, output: output))
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
    }

    nonisolated private static func trimOutput(_ output: String) -> String {
        String(output.suffix(20_000)).trimmingCharacters(in: .whitespacesAndNewlines)
    }

    nonisolated private static func parseDetections(from output: String) -> [(path: String, threat: String)] {
        output.components(separatedBy: .newlines).compactMap { line in
            guard line.hasSuffix(" FOUND"),
                  let separator = line.range(of: ": ", options: .backwards),
                  let marker = line.range(of: " FOUND", options: .backwards),
                  separator.upperBound <= marker.lowerBound else {
                return nil
            }

            return (
                path: String(line[..<separator.lowerBound]),
                threat: String(line[separator.upperBound..<marker.lowerBound])
            )
        }
    }
}
