import Combine
import Foundation

private struct ClamAVCommandResult: Sendable {
    let exitCode: Int32
    let output: String
}

@MainActor
final class ClamAVManager: ObservableObject {
    @Published private(set) var scannerPath: String?
    @Published private(set) var updaterPath: String?
    @Published private(set) var scannerVersion: String?
    @Published private(set) var signatureDatabasePath: URL?
    @Published private(set) var signatureDatabaseUpdatedAt: Date?
    @Published private(set) var isRefreshing = false
    @Published private(set) var isUpdatingSignatures = false
    @Published private(set) var isScanning = false
    @Published private(set) var resultMessage: String?
    @Published private(set) var detectedFiles: [(path: String, threat: String)] = []
    @Published private(set) var operationOutput = ""
    @Published private(set) var operationError: String?

    var isInstalled: Bool { scannerPath != nil }
    var hasSignatures: Bool { signatureDatabasePath != nil }

    private let fileManager = FileManager.default

    private var managedDatabaseDirectory: URL {
        fileManager.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/ClamAV", isDirectory: true)
    }

    func refreshStatus() async {
        guard !isRefreshing else { return }
        isRefreshing = true
        defer { isRefreshing = false }

        scannerPath = findExecutable(named: "clamscan")
        updaterPath = findExecutable(named: "freshclam")
        refreshSignatureDatabaseStatus()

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
        guard let updaterPath else {
            operationError = "FreshClam was not found. Install the ClamAV engine first."
            return
        }

        isUpdatingSignatures = true
        resultMessage = nil
        operationError = nil
        operationOutput = ""
        defer { isUpdatingSignatures = false }

        do {
            try fileManager.createDirectory(at: managedDatabaseDirectory, withIntermediateDirectories: true)
            let configURL = managedDatabaseDirectory.appendingPathComponent("freshclam.conf")
            try writeFreshClamConfiguration(to: configURL)

            let result = try await runCommand(
                executablePath: updaterPath,
                arguments: ["--config-file=\(configURL.path)"]
            )
            operationOutput = Self.trimOutput(result.output)

            guard result.exitCode == 0 else {
                operationError = "FreshClam exited with code \(result.exitCode). Check the output below."
                return
            }

            await refreshStatus()
            if hasSignatures {
                resultMessage = "Virus signatures are up to date."
            } else {
                operationError = "FreshClam completed but no signature database files were found. Check the output below."
            }
        } catch {
            operationError = error.localizedDescription
        }
    }

    func scan(_ targets: [URL]) async {
        detectedFiles = []
        guard let scannerPath else {
            operationError = "ClamAV was not found. Install the ClamAV engine first."
            return
        }
        guard let signatureDatabasePath else {
            operationError = "No virus signatures were found. Update signatures before scanning."
            return
        }
        guard !targets.isEmpty else { return }

        isScanning = true
        resultMessage = nil
        operationError = nil
        operationOutput = ""
        defer { isScanning = false }

        let arguments = [
            "--recursive",
            "--infected",
            "--database=\(signatureDatabasePath.path)"
        ] + targets.map(\.path)

        do {
            let result = try await runCommand(executablePath: scannerPath, arguments: arguments)
            operationOutput = Self.trimOutput(result.output)
            detectedFiles = Self.parseDetections(from: result.output)

            switch result.exitCode {
            case 0:
                resultMessage = "Scan complete. No threats found."
            case 1:
                resultMessage = "Scan complete. ClamAV reported a detection."
            default:
                operationError = "ClamScan exited with code \(result.exitCode). Check the output below."
            }
            refreshSignatureDatabaseStatus()
        } catch {
            operationError = error.localizedDescription
        }
    }

    private func findExecutable(named name: String) -> String? {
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
            if fileManager.isExecutableFile(atPath: path) {
                return path
            }
        }
        return nil
    }

    private func refreshSignatureDatabaseStatus() {
        signatureDatabasePath = signatureDatabaseDirectories().first(where: { !signatureFiles(in: $0).isEmpty })
        signatureDatabaseUpdatedAt = signatureDatabasePath
            .flatMap { signatureFiles(in: $0).compactMap(modificationDate(of:)).max() }
    }

    private func signatureDatabaseDirectories() -> [URL] {
        [
            managedDatabaseDirectory,
            URL(fileURLWithPath: "/opt/local/share/clamav", isDirectory: true),
            URL(fileURLWithPath: "/opt/homebrew/var/lib/clamav", isDirectory: true),
            URL(fileURLWithPath: "/usr/local/var/lib/clamav", isDirectory: true),
            URL(fileURLWithPath: "/usr/local/share/clamav", isDirectory: true),
            URL(fileURLWithPath: "/usr/local/clamav/share/clamav", isDirectory: true)
        ]
    }

    private func signatureFiles(in directory: URL) -> [URL] {
        guard let contents = try? fileManager.contentsOfDirectory(
            at: directory,
            includingPropertiesForKeys: [.contentModificationDateKey],
            options: [.skipsHiddenFiles]
        ) else {
            return []
        }

        return contents.filter {
            ["cvd", "cld"].contains($0.pathExtension.lowercased())
        }
    }

    private func modificationDate(of url: URL) -> Date? {
        try? url.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate
    }

    private func writeFreshClamConfiguration(to url: URL) throws {
        let contents = """
        DatabaseDirectory \(managedDatabaseDirectory.path)
        DatabaseMirror database.clamav.net
        Checks 1
        """
        try contents.write(to: url, atomically: true, encoding: .utf8)
        try fileManager.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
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

    private static func trimOutput(_ output: String) -> String {
        String(output.suffix(20_000)).trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private static func parseDetections(from output: String) -> [(path: String, threat: String)] {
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
