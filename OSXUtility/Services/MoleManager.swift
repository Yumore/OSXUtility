import Combine
import Foundation

private struct MoleCommandResult: Sendable {
    let exitCode: Int32
    let output: String
}

@MainActor
final class MoleManager: ObservableObject {
    @Published private(set) var statusMessage = "Ready"
    @Published private(set) var operationOutput = ""
    @Published private(set) var latestOutput = ""
    @Published private(set) var operationError: String?
    @Published private(set) var molePath: String?
    @Published private(set) var isRunning = false
    @Published private(set) var didFinish = false

    private let fileManager = FileManager.default
    private let installerURL = URL(string: "https://raw.githubusercontent.com/tw93/Mole/main/install.sh")!

    func installAndClean() async {
        guard !isRunning else { return }
        isRunning = true
        didFinish = false
        operationError = nil
        operationOutput = ""
        latestOutput = ""
        defer {
            isRunning = false
            didFinish = true
        }

        do {
            statusMessage = "Checking whether Mole is installed…"
            if let installedPath = findMoleExecutable() {
                molePath = installedPath
                appendOutput("Found Mole at \(installedPath)")
            } else {
                statusMessage = "Installing Mole to ~/.local/bin…"
                appendOutput("Mole was not found. Installing the official CLI into the current user account.")
                try await installMole()
                guard let installedPath = findMoleExecutable() else {
                    throw MoleManagerError.executableNotFound
                }
                molePath = installedPath
                appendOutput("Mole installed at \(installedPath)")
            }

            guard let molePath else {
                throw MoleManagerError.executableNotFound
            }

            statusMessage = "Running mo clean…"
            appendOutput("Executing: \(molePath) clean")
            let result = try await runProcess(executablePath: molePath, arguments: ["clean"])
            appendOutput(result.output)

            guard result.exitCode == 0 else {
                throw MoleManagerError.commandFailed(result.exitCode)
            }
            statusMessage = "Mole cleanup completed."
        } catch {
            operationError = error.localizedDescription
            statusMessage = "Mole operation failed."
        }
    }

    private func installMole() async throws {
        let command = "set -o pipefail; /usr/bin/curl -fsSL \(installerURL.absoluteString) | /bin/bash -s -- --prefix \"$HOME/.local/bin\""
        let result = try await runProcess(executablePath: "/bin/bash", arguments: ["-c", command])
        appendOutput(result.output)
        guard result.exitCode == 0 else {
            throw MoleManagerError.installationFailed(result.exitCode)
        }
    }

    private func findMoleExecutable() -> String? {
        let home = fileManager.homeDirectoryForCurrentUser.path
        let searchDirectories = [
            "\(home)/.local/bin",
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/opt/local/bin"
        ] + (ProcessInfo.processInfo.environment["PATH"] ?? "")
            .split(separator: ":")
            .map(String.init)

        for executableName in ["mo", "mole"] {
            for directory in searchDirectories {
                let path = URL(fileURLWithPath: directory, isDirectory: true)
                    .appendingPathComponent(executableName)
                    .path
                if fileManager.isExecutableFile(atPath: path) {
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

    var errorDescription: String? {
        switch self {
        case .executableNotFound:
            return "Mole installation finished, but its command could not be found in ~/.local/bin or the standard Homebrew and MacPorts paths."
        case .installationFailed(let exitCode):
            return "The official Mole installer exited with code \(exitCode). Check the console output for details."
        case .commandFailed(let exitCode):
            return "The `mo clean` command exited with code \(exitCode). Check the console output for details."
        }
    }
}
