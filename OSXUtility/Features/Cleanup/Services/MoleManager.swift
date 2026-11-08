import Combine
import Foundation

private struct MoleCommandResult: Sendable {
    let exitCode: Int32
    let output: String
}

private enum MoleRelease {
    static let version = "1.69.0"
    static let tag = "V1.69.0"
    static let revision = "5e44e5a7755cbce2e0d9c782ccbf6a5ddb624235"
}

@MainActor
final class MoleManager: ObservableObject {
    enum SetupPhase: Equatable {
        case checking
        case installing
        case ready
    }

    @Published private(set) var statusMessage = "Ready"
    @Published private(set) var operationOutput = ""
    @Published private(set) var latestOutput = ""
    @Published private(set) var operationError: String?
    @Published private(set) var molePath: String?
    @Published private(set) var isRunning = false

    private let fileManager = FileManager.default
    private let installerURL = URL(string: "https://raw.githubusercontent.com/tw93/Mole/\(MoleRelease.revision)/install.sh")!

    func installAndScan(onPhaseChange: @escaping @MainActor (SetupPhase) -> Void) async throws -> [String] {
        guard !isRunning else { throw MoleManagerError.alreadyRunning }
        isRunning = true
        operationError = nil
        operationOutput = ""
        latestOutput = ""
        defer {
            isRunning = false
        }

        do {
            let executablePath = try await ensureInstalled(onPhaseChange: onPhaseChange)

            if let versionResult = try? await runProcess(executablePath: executablePath, arguments: ["--version"]),
               versionResult.exitCode == 0,
               !versionResult.output.isEmpty {
                appendOutput("Mole version: \(versionResult.output)")
            }

            statusMessage = "Scanning with Mole…"
            appendOutput("Executing: \(executablePath) clean --dry-run")
            let result = try await runProcess(executablePath: executablePath, arguments: ["clean", "--dry-run"])
            appendOutput(result.output)

            guard result.exitCode == 0 else {
                throw MoleManagerError.commandFailed(result.exitCode)
            }

            let paths = try await readPreviewPaths()
            statusMessage = "Mole scan complete · \(paths.count) path(s)"
            return paths
        } catch {
            operationError = error.localizedDescription
            statusMessage = "Mole scan failed."
            throw error
        }
    }

    private func ensureInstalled(
        onPhaseChange: @escaping @MainActor (SetupPhase) -> Void
    ) async throws -> String {
        onPhaseChange(.checking)
        statusMessage = "Checking whether Mole is installed…"

        if let installedPath = await findMoleExecutable() {
            molePath = installedPath
            appendOutput("Found Mole at \(installedPath)")
            onPhaseChange(.ready)
            return installedPath
        }

        onPhaseChange(.installing)
        statusMessage = "Installing Mole to ~/.local/bin…"
        appendOutput("Mole was not found. Installing the official CLI \(MoleRelease.tag) (\(MoleRelease.revision)) into the current user account.")
        try await installMole()

        guard let installedPath = await findMoleExecutable() else {
            throw MoleManagerError.executableNotFound
        }

        molePath = installedPath
        appendOutput("Mole installed at \(installedPath)")
        onPhaseChange(.ready)
        return installedPath
    }

    private func readPreviewPaths() async throws -> [String] {
        let previewURL = fileManager.homeDirectoryForCurrentUser
            .appendingPathComponent(".config/mole/clean-list.txt")
        return try await Task.detached(priority: .utility) {
            try Self.readPreviewPathsSynchronously(previewURL: previewURL)
        }.value
    }

    nonisolated private static func readPreviewPathsSynchronously(previewURL: URL) throws -> [String] {
        guard let contents = try? String(contentsOf: previewURL, encoding: .utf8) else {
            throw MoleManagerError.previewUnavailable
        }

        let fileManager = FileManager.default
        var paths = Set<String>()
        for line in contents.components(separatedBy: .newlines) {
            let trimmedLine = line.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmedLine.isEmpty, !trimmedLine.hasPrefix("#"), !trimmedLine.hasPrefix("===") else { continue }

            let pathPart: Substring
            if let commentRange = trimmedLine.range(of: " # ", options: .backwards) {
                pathPart = trimmedLine[..<commentRange.lowerBound]
            } else {
                pathPart = trimmedLine[...]
            }

            let candidate = String(pathPart).trimmingCharacters(in: .whitespacesAndNewlines)
            guard candidate.hasPrefix("/") || candidate.hasPrefix("~/") else { continue }
            let expanded = NSString(string: candidate).expandingTildeInPath
            let normalized = URL(fileURLWithPath: expanded).standardizedFileURL.path
            if fileManager.fileExists(atPath: normalized) {
                paths.insert(normalized)
            }
        }
        return paths.sorted()
    }

    private func installMole() async throws {
        let command = "set -o pipefail; /usr/bin/curl -fsSL \(installerURL.absoluteString) | /bin/bash -s -- \(MoleRelease.version) --prefix \"$HOME/.local/bin\""
        let result = try await runProcess(executablePath: "/bin/bash", arguments: ["-c", command])
        appendOutput(result.output)
        guard result.exitCode == 0 else {
            throw MoleManagerError.installationFailed(result.exitCode)
        }
    }

    private func findMoleExecutable() async -> String? {
        let home = fileManager.homeDirectoryForCurrentUser.path
        let currentPath = ProcessInfo.processInfo.environment["PATH"] ?? ""
        return await Task.detached(priority: .utility) {
            Self.findMoleExecutableSynchronously(home: home, path: currentPath)
        }.value
    }

    nonisolated private static func findMoleExecutableSynchronously(home: String, path: String) -> String? {
        let searchDirectories = [
            "\(home)/.local/bin",
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/opt/local/bin"
        ] + path
            .split(separator: ":")
            .map(String.init)

        for executableName in ["mo", "mole"] {
            for directory in searchDirectories {
                let path = URL(fileURLWithPath: directory, isDirectory: true)
                    .appendingPathComponent(executableName)
                    .path
                if FileManager.default.isExecutableFile(atPath: path) {
                    return path
                }
            }
        }
        return nil
    }

    private func runProcess(executablePath: String, arguments: [String]) async throws -> MoleCommandResult {
        try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                let process = Process()
                let outputPipe = Pipe()
                process.executableURL = URL(fileURLWithPath: executablePath)
                process.arguments = arguments
                process.standardOutput = outputPipe
                process.standardError = outputPipe
                process.environment = Self.processEnvironment()

                do {
                    try process.run()
                    let outputData = outputPipe.fileHandleForReading.readDataToEndOfFile()
                    process.waitUntilExit()
                    let output = String(data: outputData, encoding: .utf8) ?? ""
                    continuation.resume(returning: MoleCommandResult(
                        exitCode: process.terminationStatus,
                        output: String(output.suffix(40_000)).trimmingCharacters(in: .whitespacesAndNewlines)
                    ))
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
    }

    nonisolated private static func processEnvironment() -> [String: String] {
        var environment = ProcessInfo.processInfo.environment
        let extraPaths = ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"]
        let currentPath = environment["PATH"] ?? "/usr/bin:/bin:/usr/sbin:/sbin"
        environment["PATH"] = (extraPaths + [currentPath]).joined(separator: ":")
        environment["NO_COLOR"] = "1"
        environment["GIT_TERMINAL_PROMPT"] = "0"
        return environment
    }

    private func appendOutput(_ text: String) {
        let cleanedText = text.replacingOccurrences(of: "\r", with: "\n")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cleanedText.isEmpty else { return }
        latestOutput = cleanedText
        operationOutput += (operationOutput.isEmpty ? "" : "\n") + cleanedText
        operationOutput = String(operationOutput.suffix(40_000))
    }
}

private enum MoleManagerError: LocalizedError {
    case executableNotFound
    case installationFailed(Int32)
    case commandFailed(Int32)
    case previewUnavailable
    case alreadyRunning

    var errorDescription: String? {
        switch self {
        case .executableNotFound:
            return "Mole installation finished, but its command could not be found in ~/.local/bin or the standard Homebrew and MacPorts paths."
        case .installationFailed(let exitCode):
            return "The official Mole installer exited with code \(exitCode). Check the console output for details."
        case .commandFailed(let exitCode):
            return "The `mo clean --dry-run` command exited with code \(exitCode). Check the console output for details."
        case .previewUnavailable:
            return "Mole completed the preview but did not create ~/.config/mole/clean-list.txt."
        case .alreadyRunning:
            return "A Mole scan is already running."
        }
    }
}
