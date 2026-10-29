import Foundation

struct BeagleXOrphanFileService {
    private static let candidateLimit = 1_000

    func discover() async -> [BeagleXOrphanFile] {
        await Task.detached(priority: .utility) {
            let home = FileManager.default.homeDirectoryForCurrentUser
            let library = home.appendingPathComponent("Library", isDirectory: true)
            let installedBundleIDs = Self.installedBundleIdentifiers(home: home)
            let roots: [(URL, String)] = [
                (library.appendingPathComponent("Caches", isDirectory: true), "Caches"),
                (library.appendingPathComponent("Logs", isDirectory: true), "Logs"),
                (library.appendingPathComponent("Application Support", isDirectory: true), "Application Support"),
                (library.appendingPathComponent("Containers", isDirectory: true), "Containers"),
                (library.appendingPathComponent("Preferences", isDirectory: true), "Preferences"),
                (library.appendingPathComponent("Preferences/ByHost", isDirectory: true), "Preferences by Host"),
                (library.appendingPathComponent("Saved Application State", isDirectory: true), "Saved Application State")
            ]
            var results: [BeagleXOrphanFile] = []
            var visited = Set<String>()

            for (root, category) in roots {
                guard let children = try? FileManager.default.contentsOfDirectory(
                    at: root,
                    includingPropertiesForKeys: [.isRegularFileKey, .isDirectoryKey, .isSymbolicLinkKey, .isPackageKey, .contentModificationDateKey],
                    options: [.skipsHiddenFiles]
                ) else { continue }
                for child in children {
                    if Task.isCancelled { return results }
                    guard let bundleID = Self.bundleIdentifier(from: child.lastPathComponent),
                          !bundleID.hasPrefix("com.apple."),
                          !installedBundleIDs.contains(bundleID),
                          visited.insert(child.standardizedFileURL.path).inserted,
                          let values = try? child.resourceValues(forKeys: [
                            .isRegularFileKey, .isDirectoryKey, .isSymbolicLinkKey, .isPackageKey, .contentModificationDateKey
                          ]),
                          values.isSymbolicLink != true,
                          values.isPackage != true,
                          values.isRegularFile == true || values.isDirectory == true else { continue }

                    results.append(BeagleXOrphanFile(
                        bundleIdentifier: bundleID,
                        name: child.lastPathComponent,
                        path: child.standardizedFileURL.path,
                        category: category,
                        sizeBytes: Self.size(of: child),
                        modifiedDate: values.contentModificationDate ?? .distantPast
                    ))
                    if results.count >= Self.candidateLimit { return results }
                }
            }
            return results.sorted {
                if $0.sizeBytes != $1.sizeBytes { return $0.sizeBytes > $1.sizeBytes }
                return $0.name.localizedStandardCompare($1.name) == .orderedAscending
            }
        }.value
    }

    @MainActor
    func moveToTrash(_ orphan: BeagleXOrphanFile, using portsManager: PortsManager) async throws {
        let source = URL(fileURLWithPath: orphan.path).standardizedFileURL
        let library = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library", isDirectory: true)
        let unchanged = await Task.detached(priority: .utility) {
            guard Self.isContained(source, in: library),
                  let values = try? source.resourceValues(forKeys: [
                    .isRegularFileKey, .isDirectoryKey, .isSymbolicLinkKey, .isPackageKey, .contentModificationDateKey
                  ]),
                  values.isSymbolicLink != true,
                  values.isPackage != true,
                  values.isRegularFile == true || values.isDirectory == true,
                  values.contentModificationDate == orphan.modifiedDate,
                  Self.size(of: source) == orphan.sizeBytes else { return false }
            return !Self.installedBundleIdentifiers(home: FileManager.default.homeDirectoryForCurrentUser)
                .contains(orphan.bundleIdentifier)
        }.value
        guard unchanged else {
            throw NSError(domain: "BeagleX.OrphanFiles", code: 2, userInfo: [
                NSLocalizedDescriptionKey: "The selected leftover changed or its application is installed again. Review the scan before removing it."
            ])
        }

        do {
            try await Task.detached(priority: .userInitiated) {
                var resultingURL: NSURL?
                try FileManager.default.trashItem(at: source, resultingItemURL: &resultingURL)
            }.value
            portsManager.appendConsoleLog("[OSXClear] Moved reviewed orphan \(orphan.bundleIdentifier) to Trash: \(source.path)")
        } catch {
            portsManager.appendConsoleLog("[OSXClear] Failed to move orphan to Trash: \(source.path): \(error.localizedDescription)")
            throw error
        }
    }

    private static func installedBundleIdentifiers(home: URL) -> Set<String> {
        let roots = [
            URL(fileURLWithPath: "/Applications", isDirectory: true),
            home.appendingPathComponent("Applications", isDirectory: true),
            URL(fileURLWithPath: "/System/Applications", isDirectory: true),
            URL(fileURLWithPath: "/System/Library/CoreServices", isDirectory: true)
        ]
        var identifiers = Set<String>()
        for root in roots {
            guard let children = try? FileManager.default.contentsOfDirectory(
                at: root,
                includingPropertiesForKeys: [.isDirectoryKey, .isSymbolicLinkKey],
                options: [.skipsHiddenFiles]
            ) else { continue }
            for child in children where child.pathExtension == "app" {
                guard (try? child.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey]))?.isSymbolicLink != true,
                      let bundleID = Bundle(url: child)?.bundleIdentifier else { continue }
                identifiers.insert(bundleID)
            }
        }
        return identifiers
    }

    private static func bundleIdentifier(from filename: String) -> String? {
        var candidate = filename
        for suffix in [".savedState", ".lockfile", ".plist"] where candidate.hasSuffix(suffix) {
            candidate.removeLast(suffix.count)
        }
        if let byHostUUID = candidate.range(of: #"\.[0-9A-Fa-f-]{24,}$"#, options: .regularExpression) {
            candidate = String(candidate[..<byHostUUID.lowerBound])
        }
        guard candidate.split(separator: ".").count >= 2,
              candidate.unicodeScalars.allSatisfy({
                  CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._-").contains($0)
              }) else { return nil }
        return candidate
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
            guard let childValues = try? child.resourceValues(forKeys: [
                .fileSizeKey, .isRegularFileKey, .isSymbolicLinkKey, .isPackageKey
            ]), childValues.isRegularFile == true,
                  childValues.isSymbolicLink != true,
                  childValues.isPackage != true else { continue }
            total += Int64(childValues.fileSize ?? 0)
        }
        return total
    }
}
