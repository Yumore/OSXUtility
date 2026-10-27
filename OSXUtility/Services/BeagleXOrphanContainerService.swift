import Foundation

struct BeagleXOrphanContainerService {
    func discover() async -> [BeagleXOrphanContainer] {
        await Task.detached(priority: .utility) {
            let manager = FileManager.default
            let home = manager.homeDirectoryForCurrentUser
            let containerRoot = home.appendingPathComponent("Library/Containers", isDirectory: true)
            guard let installedBundleIDs = Self.installedBundleIdentifiers(home: home),
                  let containers = try? manager.contentsOfDirectory(
                    at: containerRoot,
                    includingPropertiesForKeys: [.isDirectoryKey, .isSymbolicLinkKey, .contentModificationDateKey]
                  ) else { return [] }

            return containers.compactMap { containerURL -> BeagleXOrphanContainer? in
                guard let values = try? containerURL.resourceValues(forKeys: [
                    .isDirectoryKey, .isSymbolicLinkKey, .contentModificationDateKey
                ]), values.isDirectory == true, values.isSymbolicLink != true else { return nil }

                let metadataURL = containerURL.appendingPathComponent(".com.apple.containermanagerd.metadata.plist")
                guard let data = try? Data(contentsOf: metadataURL),
                      let propertyList = try? PropertyListSerialization.propertyList(from: data, format: nil),
                      let bundleID = Self.containerBundleIdentifier(in: propertyList),
                      Self.isValidBundleIdentifier(bundleID),
                      !installedBundleIDs.contains(bundleID) else { return nil }

                return BeagleXOrphanContainer(
                    bundleIdentifier: bundleID,
                    path: containerURL.standardizedFileURL.path,
                    sizeBytes: Self.size(of: containerURL),
                    modifiedDate: values.contentModificationDate ?? .distantPast
                )
            }.sorted { $0.bundleIdentifier.localizedStandardCompare($1.bundleIdentifier) == .orderedAscending }
        }.value
    }

    @MainActor
    func moveToTrash(_ container: BeagleXOrphanContainer, using portsManager: PortsManager) async throws {
        let url = URL(fileURLWithPath: container.path).standardizedFileURL
        let containerRoot = FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Containers", isDirectory: true).standardizedFileURL
        let isStillOrphan = await Task.detached(priority: .utility) {
            guard Self.isValidBundleIdentifier(container.bundleIdentifier),
                  Self.isContained(url, in: containerRoot),
                  let values = try? url.resourceValues(forKeys: [
                    .isDirectoryKey, .isSymbolicLinkKey, .contentModificationDateKey
                  ]), values.isDirectory == true, values.isSymbolicLink != true,
                  values.contentModificationDate == container.modifiedDate,
                  Self.size(of: url) == container.sizeBytes,
                  let data = try? Data(contentsOf: url.appendingPathComponent(".com.apple.containermanagerd.metadata.plist")),
                  let plist = try? PropertyListSerialization.propertyList(from: data, format: nil),
                  Self.containerBundleIdentifier(in: plist) == container.bundleIdentifier,
                  let installed = Self.installedBundleIdentifiers(home: FileManager.default.homeDirectoryForCurrentUser) else {
                return false
            }
            return !installed.contains(container.bundleIdentifier)
        }.value
        guard isStillOrphan else { throw Self.changedTargetError(container.path) }

        let exists = await Task.detached(priority: .utility) {
            FileManager.default.fileExists(atPath: url.path)
        }.value
        guard exists else {
            portsManager.appendConsoleLog("[Applications] Skip missing orphan container: \(url.path)")
            return
        }
        do {
            try await Task.detached(priority: .userInitiated) {
                var resultingURL: NSURL?
                try FileManager.default.trashItem(at: url, resultingItemURL: &resultingURL)
            }.value
            portsManager.appendConsoleLog("[Applications] Moved reviewed orphan container to Trash: \(url.path)")
        } catch {
            do {
                try await moveToUserTrash(url, using: portsManager)
                portsManager.appendConsoleLog("[Applications] Moved reviewed orphan container to user Trash: \(url.path)")
            } catch {
                let message = "\(url.path): \(error.localizedDescription)"
                portsManager.appendConsoleLog("[Applications] Failed to move orphan container to Trash: \(message)")
                throw NSError(domain: "BeagleX.Uninstaller", code: 1, userInfo: [NSLocalizedDescriptionKey: message])
            }
        }
    }

    @MainActor
    private func moveToUserTrash(_ url: URL, using portsManager: PortsManager) async throws {
        let sourcePath = url.path
        let destinationPath = try await Task.detached(priority: .utility) {
            let trash = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".Trash", isDirectory: true)
            try FileManager.default.createDirectory(at: trash, withIntermediateDirectories: true)
            return trash.appendingPathComponent(UUID().uuidString + "-" + url.lastPathComponent).path
        }.value
        let command = "/bin/mv -- \(Self.shellQuote(sourcePath)) \(Self.shellQuote(destinationPath)) && /usr/sbin/chown -R \(Self.shellQuote(NSUserName())) \(Self.shellQuote(destinationPath))"
        _ = try await portsManager.runPrivilegedCommand(command)
    }

    private static func installedBundleIdentifiers(home: URL) -> Set<String>? {
        let roots = [
            URL(fileURLWithPath: "/Applications", isDirectory: true),
            home.appendingPathComponent("Applications", isDirectory: true),
            URL(fileURLWithPath: "/System/Applications", isDirectory: true),
            URL(fileURLWithPath: "/System/Library/CoreServices", isDirectory: true)
        ]
        var identifiers = Set<String>()
        var scannedAnyRoot = false
        for root in roots where FileManager.default.fileExists(atPath: root.path) {
            guard let children = try? FileManager.default.contentsOfDirectory(
                at: root,
                includingPropertiesForKeys: [.isSymbolicLinkKey]
            ) else { continue }
            scannedAnyRoot = true
            for appURL in children where appURL.pathExtension == "app" {
                guard (try? appURL.resourceValues(forKeys: [.isSymbolicLinkKey]).isSymbolicLink) != true,
                      let identifier = Bundle(url: appURL)?.bundleIdentifier else { continue }
                identifiers.insert(identifier)
            }
        }
        return scannedAnyRoot ? identifiers : nil
    }

    private static func containerBundleIdentifier(in propertyList: Any) -> String? {
        if let dictionary = propertyList as? [String: Any] {
            if let value = dictionary["MCMMetadataIdentifier"] as? String { return value }
            for value in dictionary.values {
                if let identifier = containerBundleIdentifier(in: value) { return identifier }
            }
        } else if let array = propertyList as? [Any] {
            for value in array {
                if let identifier = containerBundleIdentifier(in: value) { return identifier }
            }
        }
        return nil
    }

    private static func isValidBundleIdentifier(_ bundleID: String) -> Bool {
        let components = bundleID.split(separator: ".")
        return components.count >= 2 && components.allSatisfy { component in
            !component.isEmpty && component.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-") }
        }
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

    private static func changedTargetError(_ path: String) -> NSError {
        NSError(domain: "BeagleX.Uninstaller", code: 2, userInfo: [
            NSLocalizedDescriptionKey: "Target changed or is outside the reviewed location: \(path)"
        ])
    }

    private static func shellQuote(_ value: String) -> String {
        "'" + value.replacingOccurrences(of: "'", with: "'\\''") + "'"
    }
}
