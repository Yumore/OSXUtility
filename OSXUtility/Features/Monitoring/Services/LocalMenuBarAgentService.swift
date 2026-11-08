import Foundation

/// Runs the bundled menu bar helper through the user's launchd session when
/// ServiceManagement cannot identify a locally built app without a Team ID.
enum LocalMenuBarAgentService {
    private static let label = "com.yumore.OSXUtility.MenuBarAgent.local"
    private static let helperIdentifier = "com.yumore.OSXUtility.MenuBarAgent"

    private static var serviceTarget: String { "gui/\(getuid())/\(label)" }
    private static var domainTarget: String { "gui/\(getuid())" }
    private static var supportDirectory: URL {
        FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Application Support/OSXUtility", isDirectory: true)
    }
    private static var installedHelper: URL {
        supportDirectory.appendingPathComponent("OSXUtilityMenuBarAgent.app", isDirectory: true)
    }
    private static var plistURL: URL {
        FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/LaunchAgents/\(label).plist")
    }

    static func isRunning() -> Bool {
        guard FileManager.default.fileExists(atPath: plistURL.path) else { return false }
        let result = launchctl(["print", serviceTarget])
        return result.code == 0 && result.output.contains("state = running")
    }

    static func install() throws {
        let source = Bundle.main.bundleURL
            .appendingPathComponent("Contents/Library/LoginItems/OSXUtilityMenuBarAgent.app", isDirectory: true)
        guard Bundle(url: source)?.bundleIdentifier == helperIdentifier else {
            throw LocalAgentError("应用包中没有有效的菜单栏监控服务。")
        }

        let manager = FileManager.default
        let sourceExecutable = source.appendingPathComponent("Contents/MacOS/OSXUtilityMenuBarAgent")
        let installedExecutable = installedHelper.appendingPathComponent("Contents/MacOS/OSXUtilityMenuBarAgent")
        let sourceInfo = source.appendingPathComponent("Contents/Info.plist")
        let installedInfo = installedHelper.appendingPathComponent("Contents/Info.plist")
        let needsCopy = !manager.fileExists(atPath: installedExecutable.path)
            || !manager.contentsEqual(atPath: sourceExecutable.path, andPath: installedExecutable.path)
            || !manager.contentsEqual(atPath: sourceInfo.path, andPath: installedInfo.path)
        let needsRegistration = !isRunning()
        guard needsCopy || needsRegistration else { return }

        _ = launchctl(["bootout", serviceTarget])
        try manager.createDirectory(at: supportDirectory, withIntermediateDirectories: true)
        if needsCopy {
            let staged = supportDirectory.appendingPathComponent("OSXUtilityMenuBarAgent.staged.app")
            if manager.fileExists(atPath: staged.path) { try manager.removeItem(at: staged) }
            try manager.copyItem(at: source, to: staged)
            if manager.fileExists(atPath: installedHelper.path) { try manager.removeItem(at: installedHelper) }
            try manager.moveItem(at: staged, to: installedHelper)
        }

        try manager.createDirectory(at: plistURL.deletingLastPathComponent(), withIntermediateDirectories: true)
        let propertyList: [String: Any] = [
            "Label": label,
            "ProgramArguments": [installedExecutable.path],
            "RunAtLoad": true,
            "KeepAlive": true
        ]
        let data = try PropertyListSerialization.data(fromPropertyList: propertyList, format: .xml, options: 0)
        try data.write(to: plistURL, options: .atomic)
        let result = launchctl(["bootstrap", domainTarget, plistURL.path])
        guard result.code == 0 else {
            throw LocalAgentError("启动菜单栏监控服务失败：\(result.output)")
        }
    }

    static func removeIfInstalled() throws {
        guard FileManager.default.fileExists(atPath: plistURL.path) else { return }
        _ = launchctl(["bootout", serviceTarget])
        try FileManager.default.removeItem(at: plistURL)
        if FileManager.default.fileExists(atPath: installedHelper.path) {
            try FileManager.default.removeItem(at: installedHelper)
        }
    }

    private static func launchctl(_ arguments: [String]) -> (code: Int32, output: String) {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/bin/launchctl")
        process.arguments = arguments
        let output = Pipe()
        process.standardOutput = output
        process.standardError = output
        do {
            try process.run()
            let data = output.fileHandleForReading.readDataToEndOfFile()
            process.waitUntilExit()
            return (process.terminationStatus, String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines))
        } catch {
            return (-1, error.localizedDescription)
        }
    }
}

private struct LocalAgentError: LocalizedError {
    let message: String

    init(_ message: String) { self.message = message }
    var errorDescription: String? { message }
}
