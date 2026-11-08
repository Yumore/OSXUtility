import Foundation
import Darwin

/// Runs Homebrew through a pseudo-terminal and streams readable output as it arrives.
struct HomebrewCommandRunner {
    private static let outputLimit = 50_000
    private static let progressPattern = try! NSRegularExpression(pattern: #"(\d{1,3}(?:\.\d+)?)%"#)
    private static let ansiPattern = try! NSRegularExpression(pattern: "\u{001B}\\[[0-?]*[ -/]*[@-~]")

    static func run(
        executable: String,
        arguments: [String],
        operationLabel: String,
        environmentOverrides: [String: String] = [:],
        onOutput: @escaping @Sendable (String) -> Void
    ) async -> (output: String, error: String, exitCode: Int32) {
        await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .utility).async {
                let process = Process()
                let outputPipe = Pipe()
                let sizedExec = #"stty rows 50 cols 200 2>/dev/null; exec "$0" "$@""#
                process.executableURL = URL(fileURLWithPath: "/usr/bin/script")
                process.arguments = ["-q", "/dev/null", "/bin/sh", "-c", sizedExec, executable] + arguments
                process.standardInput = FileHandle.nullDevice
                process.standardOutput = outputPipe
                process.standardError = outputPipe
                var environment = ProcessInfo.processInfo.environment
                environment["TERM"] = "xterm-256color"
                environment["HOMEBREW_NO_ASK"] = "1"
                environment["HOMEBREW_NO_ENV_HINTS"] = "1"
                environment["HOMEBREW_NO_AUTO_UPDATE"] = "1"
                environment["HOMEBREW_FORCE_API_AUTO_UPDATE"] = "1"
                environment["HOMEBREW_CURL_PATH"] = "/usr/bin/curl"
                environment.merge(environmentOverrides) { _, newValue in newValue }
                process.environment = environment

                do {
                    if environmentOverrides["HOMEBREW_GIT_PATH"] != nil {
                        try AnnexHomebrewManager.ensureGitShim()
                    }
                    try process.run()
                } catch {
                    try? outputPipe.fileHandleForReading.close()
                    continuation.resume(returning: ("", error.localizedDescription, -1))
                    return
                }

                let fileHandle = outputPipe.fileHandleForReading
                let descriptor = fileHandle.fileDescriptor
                var pending = Data()
                var capturedOutput = ""
                var lastProgress: Int?

                func appendCapture(_ line: String) {
                    capturedOutput.append(line)
                    capturedOutput.append("\n")
                    if capturedOutput.count > outputLimit {
                        capturedOutput = String(capturedOutput.suffix(outputLimit))
                    }
                }

                func emit(_ data: Data) {
                    let raw = String(decoding: data, as: UTF8.self)
                    let range = NSRange(raw.startIndex..<raw.endIndex, in: raw)
                    let withoutANSI = Self.ansiPattern.stringByReplacingMatches(
                        in: raw,
                        range: range,
                        withTemplate: ""
                    )
                    let line = String(withoutANSI.unicodeScalars.filter {
                        $0 == "\t" || $0.value >= 0x20
                    }).trimmingCharacters(in: .whitespacesAndNewlines)
                    guard !line.isEmpty else { return }

                    let lowercased = line.lowercased()
                    if lowercased.contains("downloading") {
                        lastProgress = nil
                    }

                    let lineRange = NSRange(line.startIndex..<line.endIndex, in: line)
                    if line.contains("#"),
                       let match = Self.progressPattern.firstMatch(in: line, range: lineRange),
                       let matchRange = Range(match.range(at: 1), in: line),
                       let percent = Double(line[matchRange]) {
                        let roundedPercent = Int(percent.rounded())
                        if roundedPercent != lastProgress {
                            lastProgress = roundedPercent
                            let progressLine = "[下载进度] \(operationLabel)：\(roundedPercent)%"
                            appendCapture(progressLine)
                            onOutput(progressLine)
                        }
                        return
                    }

                    appendCapture(line)
                    onOutput(line)
                }

                var readBuffer = [UInt8](repeating: 0, count: 16 * 1024)
                while true {
                    let byteCount = readBuffer.withUnsafeMutableBytes { buffer in
                        Darwin.read(descriptor, buffer.baseAddress, buffer.count)
                    }
                    if byteCount > 0 {
                        pending.append(contentsOf: readBuffer.prefix(byteCount))
                        while let delimiter = pending.firstIndex(where: { $0 == 0x0A || $0 == 0x0D }) {
                            emit(Data(pending[..<delimiter]))
                            pending.removeSubrange(...delimiter)
                        }
                        continue
                    }
                    if byteCount < 0 && errno == EINTR { continue }
                    if byteCount < 0 {
                        capturedOutput.append("\n[output read error: \(String(cString: strerror(errno)))]")
                    }
                    break
                }
                if !pending.isEmpty { emit(pending) }
                process.waitUntilExit()
                try? fileHandle.close()
                continuation.resume(returning: (capturedOutput, "", process.terminationStatus))
            }
        }
    }
}
