import Foundation
import Darwin

struct BeagleXApplicationService {
    func size(ofApplicationAt path: String) async -> Int64 {
        await Task.detached(priority: .utility) {
            Self.size(of: URL(fileURLWithPath: path))
        }.value
    }

    func discover() async -> [BeagleXManagedApp] {
        await Task.detached(priority: .utility) {
            let manager = FileManager.default
            let home = manager.homeDirectoryForCurrentUser
            let roots = [
                URL(fileURLWithPath: "/Applications", isDirectory: true),
                home.appendingPathComponent("Applications", isDirectory: true)
            ]
            var apps: [BeagleXManagedApp] = []
            var visited = Set<String>()

            for root in roots where manager.fileExists(atPath: root.path) {
                let children = (try? manager.contentsOfDirectory(
                    at: root,
                    includingPropertiesForKeys: [.isPackageKey, .isSymbolicLinkKey]
                )) ?? []
                for appURL in children where appURL.pathExtension == "app" {
                    guard let values = try? appURL.resourceValues(forKeys: [.isSymbolicLinkKey]),
                          values.isSymbolicLink != true,
                          let bundle = Bundle(url: appURL),
                          let bundleID = bundle.bundleIdentifier,
                          visited.insert(bundleID).inserted else { continue }
                    let info = bundle.infoDictionary ?? [:]
                    let name = (info["CFBundleDisplayName"] as? String)
                        ?? (info["CFBundleName"] as? String)
                        ?? appURL.deletingPathExtension().lastPathComponent
                    let installDate = (try? appURL.resourceValues(forKeys: [.creationDateKey]))?.creationDate ?? .distantPast
                    let residuals = Self.residuals(bundleID: bundleID, home: home)
                    apps.append(BeagleXManagedApp(
                        bundleIdentifier: bundleID,
                        name: name,
                        version: (info["CFBundleShortVersionString"] as? String) ?? "—",
                        path: appURL.standardizedFileURL.path,
                        sizeBytes: Self.size(of: appURL),
                        residuals: residuals,
                        developer: Self.developerName(bundleIdentifier: bundleID, info: info),
                        installDate: installDate
                    ))
                }
            }
            return apps.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
        }.value
    }

    @MainActor
    func uninstall(
        _ app: BeagleXManagedApp,
        residualPaths: Set<String>,
        using portsManager: PortsManager
    ) async throws -> ApplicationUninstallRecord {
        let appTarget = try await Task.detached(priority: .userInitiated) {
            let manager = FileManager.default
            let appURL = URL(fileURLWithPath: app.path).standardizedFileURL
            let home = manager.homeDirectoryForCurrentUser.standardizedFileURL
            let userApplications = [
                URL(fileURLWithPath: "/Applications", isDirectory: true).standardizedFileURL,
                home.appendingPathComponent("Applications", isDirectory: true)
            ]
            guard userApplications.contains(where: { Self.isContained(appURL, in: $0) }),
                  !app.isSystemApp,
                  let values = try? appURL.resourceValues(forKeys: [.isDirectoryKey, .isPackageKey, .isSymbolicLinkKey]),
                  values.isDirectory == true,
                  values.isPackage == true,
                  values.isSymbolicLink != true,
                  (Bundle(url: appURL)?.bundleIdentifier == app.bundleIdentifier
                    || (app.bundleIdentifier == app.path && app.residuals.isEmpty)),
                  app.sizeBytes == 0 || Self.size(of: appURL) == app.sizeBytes else {
                throw Self.changedTargetError(app.path)
            }
            return appURL
        }.value

        let selectedResiduals = app.residuals.filter { residualPaths.contains($0.path) }
        guard selectedResiduals.count == residualPaths.count else {
            throw Self.changedTargetError("Selected application leftovers")
        }
        let libraryRoot = FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library", isDirectory: true).standardizedFileURL
        let approvedResiduals = await Task.detached(priority: .utility) {
            selectedResiduals.filter { residual in
                let url = URL(fileURLWithPath: residual.path).standardizedFileURL
                return Self.isUnchanged(residual, at: url) && Self.isContained(url, in: libraryRoot)
            }
        }.value
        guard approvedResiduals.count == selectedResiduals.count else {
            throw Self.changedTargetError("One or more selected application leftovers")
        }

        let appTrashPath = try await moveToTrash(appTarget, using: portsManager)?.path
        var record = ApplicationUninstallRecord(
            id: UUID(),
            bundleIdentifier: app.bundleIdentifier,
            applicationName: app.name,
            applicationVersion: app.version,
            uninstalledAt: Date(),
            items: [ApplicationUninstallRecord.Item(
                originalPath: appTarget.path,
                trashedPath: appTrashPath,
                kind: .application,
                displayName: app.name
            )]
        )
        await saveHistory(record, using: portsManager)
        var failures: [String] = []
        for residual in approvedResiduals {
            let url = URL(fileURLWithPath: residual.path).standardizedFileURL
            let isUnchanged = await Task.detached(priority: .utility) {
                Self.isUnchanged(residual, at: url)
                    && Self.isContained(url, in: libraryRoot)
            }.value
            guard isUnchanged else {
                failures.append("\(residual.path): no longer matches the reviewed leftover")
                continue
            }
            do {
                let trashPath = try await moveToTrash(url, using: portsManager)?.path
                record.items.append(ApplicationUninstallRecord.Item(
                    originalPath: url.path,
                    trashedPath: trashPath,
                    kind: .leftover,
                    displayName: residual.name
                ))
                await saveHistory(record, using: portsManager)
            } catch {
                failures.append("\(residual.path): \(error.localizedDescription)")
            }
        }
        try Self.throwIfFailures(failures)
        return record
    }

    @MainActor
    func restore(
        _ record: ApplicationUninstallRecord,
        using portsManager: PortsManager
    ) async throws {
        var remainingItems = record.items
        var failures: [String] = []
        for item in record.items {
            guard let trashedPath = item.trashedPath else {
                failures.append("\(item.displayName): no Trash location was recorded")
                continue
            }
            let source = URL(fileURLWithPath: trashedPath).standardizedFileURL
            let destination = URL(fileURLWithPath: item.originalPath).standardizedFileURL
            let allowed = await Task.detached(priority: .utility) {
                Self.isRestorableItem(item, from: source, to: destination)
            }.value
            guard allowed else {
                failures.append("\(item.displayName): restore location changed or is unavailable")
                continue
            }

            do {
                try await Task.detached(priority: .userInitiated) {
                    try FileManager.default.moveItem(at: source, to: destination)
                }.value
            } catch {
                do {
                    let command = "/bin/mv -- \(Self.shellQuote(source.path)) \(Self.shellQuote(destination.path)) && /usr/sbin/chown -R \(Self.shellQuote(NSUserName())) \(Self.shellQuote(destination.path))"
                    _ = try await portsManager.runPrivilegedCommand(command)
                } catch {
                    failures.append("\(item.displayName): \(error.localizedDescription)")
                    continue
                }
            }
            remainingItems.removeAll { $0.id == item.id }
            portsManager.appendConsoleLog("[Applications] Restored \(item.displayName) from Trash to \(destination.path)")
        }

        if remainingItems.isEmpty {
            try await ApplicationUninstallHistoryStore.shared.remove(id: record.id)
        } else {
            var updatedRecord = record
            updatedRecord.items = remainingItems
            try await ApplicationUninstallHistoryStore.shared.upsert(updatedRecord)
        }
        try Self.throwIfFailures(failures)
    }

    @MainActor
    private func moveToTrash(
        _ url: URL,
        using portsManager: PortsManager
    ) async throws -> URL? {
        let exists = await Task.detached(priority: .utility) {
            FileManager.default.fileExists(atPath: url.path)
        }.value
        guard exists else {
            throw Self.changedTargetError(url.path)
        }
        do {
            let resultingURL = try await Task.detached(priority: .userInitiated) {
                var resultingURL: NSURL?
                try FileManager.default.trashItem(at: url, resultingItemURL: &resultingURL)
                return resultingURL as URL?
            }.value
            portsManager.appendConsoleLog("[Applications] Moved uninstall target to Trash: \(url.path)")
            return resultingURL
        } catch {
            do {
                let trashURL = try await moveToUserTrash(url, using: portsManager)
                portsManager.appendConsoleLog("[Applications] Moved uninstall target to user Trash: \(url.path)")
                return trashURL
            } catch {
                portsManager.appendConsoleLog("[Applications] Failed to move uninstall target to Trash: \(url.path): \(error.localizedDescription)")
                throw error
            }
        }
    }

    @MainActor
    private func moveToUserTrash(_ url: URL, using portsManager: PortsManager) async throws -> URL {
        let sourcePath = url.path
        let destinationPath = try await Task.detached(priority: .utility) {
            let trash = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".Trash", isDirectory: true)
            try FileManager.default.createDirectory(at: trash, withIntermediateDirectories: true)
            return trash.appendingPathComponent(UUID().uuidString + "-" + url.lastPathComponent).path
        }.value
        let command = "/bin/mv -- \(Self.shellQuote(sourcePath)) \(Self.shellQuote(destinationPath)) && /usr/sbin/chown -R \(Self.shellQuote(NSUserName())) \(Self.shellQuote(destinationPath))"
        _ = try await portsManager.runPrivilegedCommand(command)
        return URL(fileURLWithPath: destinationPath)
    }

    @MainActor
    private func saveHistory(_ record: ApplicationUninstallRecord, using portsManager: PortsManager) async {
        do {
            try await ApplicationUninstallHistoryStore.shared.upsert(record)
        } catch {
            portsManager.appendConsoleLog("[Applications] Unable to persist uninstall history for \(record.applicationName): \(error.localizedDescription)")
        }
    }

    private static func isRestorableItem(
        _ item: ApplicationUninstallRecord.Item,
        from source: URL,
        to destination: URL
    ) -> Bool {
        let manager = FileManager.default
        guard manager.fileExists(atPath: source.path),
              !manager.fileExists(atPath: destination.path),
              let sourceValues = try? source.resourceValues(forKeys: [.isSymbolicLinkKey]),
              sourceValues.isSymbolicLink != true else { return false }

        let homeTrash = manager.homeDirectoryForCurrentUser.appendingPathComponent(".Trash", isDirectory: true)
        let uid = getuid()
        let components = source.pathComponents
        let isInVolumeTrash = components.indices.contains { index in
            components[index] == ".Trashes"
                && components.dropFirst(index + 1).first == String(uid)
                && components.count > index + 2
        }
        let isInTrash = isContained(source, in: homeTrash) || isInVolumeTrash
        guard isInTrash else { return false }

        switch item.kind {
        case .application:
            let home = manager.homeDirectoryForCurrentUser.standardizedFileURL
            let roots = [URL(fileURLWithPath: "/Applications", isDirectory: true), home.appendingPathComponent("Applications", isDirectory: true)]
            return roots.contains(where: { isContained(destination, in: $0) })
                && destination.pathExtension == "app"
        case .leftover:
            let library = manager.homeDirectoryForCurrentUser.appendingPathComponent("Library", isDirectory: true)
            return isContained(destination, in: library)
        }
    }

    private static func residuals(bundleID: String, home: URL) -> [BeagleXAppResidual] {
        guard isValidBundleIdentifier(bundleID) else { return [] }
        let library = home.appendingPathComponent("Library", isDirectory: true)
        let candidates: [(URL, String, OSXClearRule.SafetyLevel, String)] = [
            (library.appendingPathComponent("Caches/\(bundleID)"), "Application cache", .safe, "Matched by the app's Bundle ID; cache can be recreated."),
            (library.appendingPathComponent("Logs/\(bundleID)"), "Application logs", .caution, "Matched by the app's Bundle ID; logs may help diagnose issues."),
            (library.appendingPathComponent("Application Support/\(bundleID)"), "Application support data", .manualReview, "Matched by Bundle ID; may contain user-created data."),
            (library.appendingPathComponent("Preferences/\(bundleID).plist"), "Application preferences", .manualReview, "Matched by Bundle ID; contains app settings."),
            (library.appendingPathComponent("Containers/\(bundleID)"), "App sandbox container", .manualReview, "Matched by Bundle ID; may contain documents or other user data."),
            (library.appendingPathComponent("Saved Application State/\(bundleID).savedState"), "Saved application state", .caution, "Matched by Bundle ID; stores the app's previous window state.")
        ]
        return candidates.compactMap { url, name, safety, explanation in
            guard let values = try? url.resourceValues(forKeys: [
                .isRegularFileKey, .isDirectoryKey, .isSymbolicLinkKey, .isPackageKey, .fileSizeKey, .contentModificationDateKey
            ]), values.isSymbolicLink != true,
               values.isRegularFile == true || values.isDirectory == true,
               values.isPackage != true else { return nil }
            return BeagleXAppResidual(
                name: name,
                path: url.standardizedFileURL.path,
                explanation: explanation,
                safetyLevel: safety,
                sizeBytes: size(of: url),
                modifiedDate: values.contentModificationDate ?? .distantPast
            )
        }
    }

    private static func isValidBundleIdentifier(_ bundleID: String) -> Bool {
        let components = bundleID.split(separator: ".")
        return components.count >= 2 && components.allSatisfy { component in
            !component.isEmpty && component.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-") }
        }
    }

    private static func developerName(bundleIdentifier: String, info: [String: Any]) -> String {
        if let copyright = info["NSHumanReadableCopyright"] as? String {
            let cleaned = copyright
                .replacingOccurrences(of: "Copyright", with: "", options: .caseInsensitive)
                .replacingOccurrences(of: "©", with: "")
                .replacingOccurrences(of: "(c)", with: "", options: .caseInsensitive)
                .trimmingCharacters(in: .whitespacesAndNewlines)
            if !cleaned.isEmpty { return cleaned }
        }
        let components = bundleIdentifier.split(separator: ".")
        guard components.count > 1 else { return "" }
        let organization = String(components[1])
        return organization.prefix(1).uppercased() + organization.dropFirst()
    }

    private static func isUnchanged(_ residual: BeagleXAppResidual, at url: URL) -> Bool {
        guard let values = try? url.resourceValues(forKeys: [
            .isRegularFileKey, .isDirectoryKey, .isSymbolicLinkKey, .isPackageKey, .contentModificationDateKey
        ]) else { return false }
        return values.isSymbolicLink != true
            && values.isPackage != true
            && (values.isRegularFile == true || values.isDirectory == true)
            && values.contentModificationDate == residual.modifiedDate
            && size(of: url) == residual.sizeBytes
    }

    private static func isContained(_ url: URL, in root: URL) -> Bool {
        let path = url.resolvingSymlinksInPath().standardizedFileURL.path
        let rootPath = root.resolvingSymlinksInPath().standardizedFileURL.path
        return path != rootPath && path.hasPrefix(rootPath.hasSuffix("/") ? rootPath : rootPath + "/")
    }

    private static func size(of url: URL) -> Int64 {
        guard let values = try? url.resourceValues(forKeys: [.isDirectoryKey, .fileSizeKey]) else { return 0 }
        if values.isDirectory != true { return Int64(values.fileSize ?? 0) }
        guard let enumerator = FileManager.default.enumerator(
            at: url,
            includingPropertiesForKeys: [.fileSizeKey, .isRegularFileKey, .isSymbolicLinkKey, .isPackageKey]
        ) else { return 0 }
        var total: Int64 = 0
        while let child = enumerator.nextObject() as? URL {
            guard let childValues = try? child.resourceValues(forKeys: [.fileSizeKey, .isRegularFileKey, .isSymbolicLinkKey, .isPackageKey]),
                  childValues.isRegularFile == true,
                  childValues.isSymbolicLink != true,
                  childValues.isPackage != true else { continue }
            total += Int64(childValues.fileSize ?? 0)
        }
        return total
    }

    private static func throwIfFailures(_ failures: [String]) throws {
        guard !failures.isEmpty else { return }
        throw NSError(domain: "BeagleX.Uninstaller", code: 1, userInfo: [
            NSLocalizedDescriptionKey: failures.joined(separator: "\n")
        ])
    }

    private static func changedTargetError(_ path: String) -> NSError {
        NSError(domain: "BeagleX.Uninstaller", code: 2, userInfo: [
            NSLocalizedDescriptionKey: "Target changed or is outside the reviewed location: \(path)"
        ])
    }

    private static func shellQuote(_ value: String) -> String {
        "'" + value.replacingOccurrences(of: "'", with: "'\\''") + "'"
    }
}
