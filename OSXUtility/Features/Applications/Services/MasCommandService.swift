import Foundation

enum MasCommandService {
    enum Action: Sendable {
        case install(isFree: Bool)
        case update
        case uninstall

        var commandName: String {
            switch self {
            case .install(let isFree): isFree ? "get" : "install"
            case .update: "update"
            case .uninstall: "uninstall"
            }
        }
    }

    enum CommandError: LocalizedError, Sendable {
        case executableNotFound
        case invalidApplicationIdentifier

        var errorDescription: String? {
            switch self {
            case .executableNotFound:
                "mas was not found in the standard Homebrew or MacPorts locations."
            case .invalidApplicationIdentifier:
                "The App Store application identifier is invalid."
            }
        }
    }

    static func executablePath() async -> String? {
        await Task.detached(priority: .utility) {
            let paths = [
                "/opt/homebrew/bin/mas",
                "/usr/local/bin/mas",
                "/opt/local/bin/mas"
            ]

            return paths.first { FileManager.default.isExecutableFile(atPath: $0) }
        }.value
    }

    static func command(
        executablePath: String,
        action: Action,
        applicationIdentifier: String
    ) throws -> String {
        guard isValidApplicationIdentifier(applicationIdentifier) else {
            throw CommandError.invalidApplicationIdentifier
        }
        return [executablePath, action.commandName, applicationIdentifier]
            .map(shellQuote)
            .joined(separator: " ")
    }

    private static func isValidApplicationIdentifier(_ value: String) -> Bool {
        let adamID = value.range(of: #"^[0-9]{1,20}$"#, options: .regularExpression) != nil
        let bundleID = value.range(of: #"^[A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]+)+$"#, options: .regularExpression) != nil
        return adamID || bundleID
    }

    private static func shellQuote(_ value: String) -> String {
        "'\(value.replacingOccurrences(of: "'", with: "'\\''"))'"
    }
}
