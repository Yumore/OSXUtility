import Foundation
import ServiceManagement

struct BeagleXLaunchItemService {
    func scan() -> [BeagleXLaunchItem] {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        let directories: [(String, BeagleXLaunchItem.Kind)] = [
            ("\(home)/Library/LaunchAgents", .userAgent),
            ("/Library/LaunchAgents", .systemAgent),
            ("/Library/LaunchDaemons", .systemDaemon)
        ]
        var items: [BeagleXLaunchItem] = []
        for (directory, kind) in directories {
            let names = (try? FileManager.default.contentsOfDirectory(atPath: directory)) ?? []
            for name in names where name.hasSuffix(".plist") || name.hasSuffix(".plist.disabled") {
                let path = URL(fileURLWithPath: directory, isDirectory: true).appendingPathComponent(name).path
                let data = try? Data(contentsOf: URL(fileURLWithPath: path))
                let plist = (try? PropertyListSerialization.propertyList(from: data ?? Data(), format: nil)) as? [String: Any]
                let plistName = name.hasSuffix(".disabled") ? String(name.dropLast(".disabled".count)) : name
                let label = (plist?["Label"] as? String) ?? URL(fileURLWithPath: plistName).deletingPathExtension().lastPathComponent
                items.append(BeagleXLaunchItem(label: label, path: path, kind: kind, isDisabled: name.hasSuffix(".disabled")))
            }
        }
        items.append(BeagleXLaunchItem(
            label: Bundle.main.bundleURL.deletingPathExtension().lastPathComponent,
            path: Bundle.main.bundleURL.path,
            kind: .loginItem,
            isDisabled: SMAppService.mainApp.status != .enabled
        ))
        return items.sorted { $0.label.localizedStandardCompare($1.label) == .orderedAscending }
    }

    func setEnabled(_ enabled: Bool, for item: BeagleXLaunchItem, portsManager: PortsManager) async throws {
        if item.kind == .loginItem {
            if enabled {
                try SMAppService.mainApp.register()
            } else {
                try await SMAppService.mainApp.unregister()
            }
            return
        }
        let activePath = item.path.hasSuffix(".disabled") ? String(item.path.dropLast(".disabled".count)) : item.path
        let targetPath = enabled ? activePath : activePath + ".disabled"
        let quote = Self.shellQuote

        if item.kind == .userAgent {
            let sourcePath = enabled ? item.path : activePath
            if !enabled {
                try await runLaunchctl(["bootout", "gui/\(getuid())", sourcePath], tolerateFailure: true)
            }
            try await Task.detached(priority: .userInitiated) {
                try FileManager.default.moveItem(atPath: sourcePath, toPath: targetPath)
            }.value
            if enabled {
                try await runLaunchctl(["bootstrap", "gui/\(getuid())", targetPath])
            }
            return
        }

        let domain = item.kind == .systemDaemon ? "system" : "gui/\(getuid())"
        if !enabled {
            _ = try await portsManager.runPrivilegedCommand("/bin/launchctl bootout \(quote(domain)) \(quote(activePath)) 2>/dev/null; /bin/mv -- \(quote(activePath)) \(quote(targetPath))")
        } else {
            _ = try await portsManager.runPrivilegedCommand("/bin/mv -- \(quote(item.path)) \(quote(activePath)) && /bin/launchctl bootstrap \(quote(domain)) \(quote(activePath))")
        }
    }

    func delete(_ item: BeagleXLaunchItem, portsManager: PortsManager) async throws {
        if item.kind == .loginItem {
            try await SMAppService.mainApp.unregister()
            return
        }
        if item.kind == .userAgent {
            try await Task.detached(priority: .userInitiated) {
                try FileManager.default.trashItem(at: URL(fileURLWithPath: item.path), resultingItemURL: nil)
            }.value
            return
        }
        let trashPath = try await Task.detached(priority: .utility) {
            let trash = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".Trash", isDirectory: true)
            try FileManager.default.createDirectory(at: trash, withIntermediateDirectories: true)
            return trash
                .appendingPathComponent(UUID().uuidString + "-" + URL(fileURLWithPath: item.path).lastPathComponent).path
        }.value
        _ = try await portsManager.runPrivilegedCommand("/bin/launchctl bootout \(item.kind == .systemDaemon ? "system" : "gui/\(getuid())") \(Self.shellQuote(item.path)) 2>/dev/null; /bin/mv -- \(Self.shellQuote(item.path)) \(Self.shellQuote(trashPath)) && /usr/sbin/chown -R \(Self.shellQuote(NSUserName())) \(Self.shellQuote(trashPath))")
    }

    private func runLaunchctl(_ arguments: [String], tolerateFailure: Bool = false) async throws {
        let status = try await Task.detached(priority: .utility) {
            let process = Process()
            process.executableURL = URL(fileURLWithPath: "/bin/launchctl")
            process.arguments = arguments
            process.standardOutput = FileHandle.nullDevice
            process.standardError = FileHandle.nullDevice
            try process.run()
            process.waitUntilExit()
            return process.terminationStatus
        }.value
        if status != 0 && !tolerateFailure {
            throw NSError(domain: "BeagleX.LaunchItems", code: Int(status), userInfo: [NSLocalizedDescriptionKey: "launchctl command failed (\(status))."])
        }
    }

    private static func shellQuote(_ value: String) -> String {
        "'" + value.replacingOccurrences(of: "'", with: "'\\''") + "'"
    }
}
