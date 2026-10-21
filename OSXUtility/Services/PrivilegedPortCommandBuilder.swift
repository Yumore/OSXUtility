import Foundation

/// Builds shell commands and AppleScript source using the quoting rules of each language.
struct PrivilegedPortCommandBuilder {
    let portCommand: String

    func command(action: String, portNames: [String]) -> String {
        portNames
            .map { "\(shellArgument(portCommand)) \(action) \(shellArgument($0))" }
            .joined(separator: " && ")
    }

    func script(for command: String) -> String {
        let escaped = command
            .replacingOccurrences(of: "\\", with: "\\\\")
            .replacingOccurrences(of: "\"", with: "\\\"")
        return "do shell script \"\(escaped)\" with administrator privileges"
    }

    private func shellArgument(_ value: String) -> String {
        "'\(value.replacingOccurrences(of: "'", with: "'\\''"))'"
    }
}
