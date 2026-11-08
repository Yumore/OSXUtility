import Foundation

struct BeagleXCacheCleanerService {
    struct CacheRoot: Hashable, Sendable {
        let path: String
        let rule: OSXClearRule
    }

    struct CleanupResult: Sendable {
        let movedPaths: [String]
        let failures: [String]
    }

    private struct ScanRoot {
        var engines: Set<BeagleXCleanerItem.ScanEngine>
        var rules: Set<OSXClearRule>
    }

    private let fileManager = FileManager.default

    private var homePath: String {
        fileManager.homeDirectoryForCurrentUser.standardizedFileURL.path
    }

    func scanCacheRoots() async -> [CacheRoot] {
        let rules = OSXClearRuleCatalog.rules
        let homePath = homePath
        return await Task.detached(priority: .utility) {
            rules.flatMap { rule in
                Self.expand(rule.pathPattern).compactMap { path in
                    guard Self.isSafeRoot(path, homePath: homePath) else { return nil }
                    return CacheRoot(path: path, rule: rule)
                }
            }
        }.value
    }

    func collectFiles(cacheRoots: [CacheRoot], molePaths: [String]) async -> [BeagleXCleanerItem] {
        let homePath = homePath
        return await Task.detached(priority: .utility) {
            var scanRoots: [String: ScanRoot] = [:]

            for root in cacheRoots {
                Self.addRoot(
                    root.path,
                    engine: .cache,
                    rule: root.rule,
                    to: &scanRoots,
                    homePath: homePath
                )
            }
            for path in molePaths {
                Self.addRoot(path, engine: .mole, rule: nil, to: &scanRoots, homePath: homePath)
            }

            let traversalRoots = Self.minimalRoots(Array(scanRoots.keys))
            var itemsByPath: [String: BeagleXCleanerItem] = [:]

            for rootPath in traversalRoots {
                let rootURL = URL(fileURLWithPath: rootPath)
                guard let values = try? rootURL.resourceValues(forKeys: [.isDirectoryKey, .isRegularFileKey, .isSymbolicLinkKey, .isPackageKey]),
                      values.isSymbolicLink != true,
                      values.isPackage != true else {
                    continue
                }

                if values.isRegularFile == true {
                    Self.addFile(rootURL, scanRoots: scanRoots, homePath: homePath, to: &itemsByPath)
                    continue
                }

                guard values.isDirectory == true,
                      let enumerator = FileManager.default.enumerator(
                        at: rootURL,
                        includingPropertiesForKeys: [.isRegularFileKey, .isSymbolicLinkKey, .isPackageKey, .fileSizeKey],
                        options: []
                      ) else {
                    continue
                }

                while let fileURL = enumerator.nextObject() as? URL {
                    if let values = try? fileURL.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey, .isPackageKey]),
                       values.isSymbolicLink == true || values.isPackage == true {
                        if values.isDirectory == true || values.isPackage == true {
                            enumerator.skipDescendants()
                        }
                        continue
                    }
                    Self.addFile(fileURL, scanRoots: scanRoots, homePath: homePath, to: &itemsByPath)
                }
            }

            return itemsByPath.values.sorted {
                if $0.folderPath == $1.folderPath {
                    return $0.name.localizedStandardCompare($1.name) == .orderedAscending
                }
                return $0.folderPath.localizedStandardCompare($1.folderPath) == .orderedAscending
            }
        }.value
    }

    func moveToTrash(_ paths: [String], among scannedItems: [BeagleXCleanerItem]) async -> CleanupResult {
        let scannedItemsByPath = Dictionary(uniqueKeysWithValues: scannedItems.map { ($0.path, $0) })
        let homePath = homePath
        return await Task.detached(priority: .userInitiated) {
            var movedPaths: [String] = []
            var failures: [String] = []

            for path in Set(paths).sorted() {
                guard let scannedItem = scannedItemsByPath[path],
                      Self.isUnchangedRegularFile(scannedItem),
                      Self.isSafeFile(path, homePath: homePath) else {
                    failures.append("\(path): no longer matches a scanned file")
                    continue
                }

                do {
                    var resultingURL: NSURL?
                    try FileManager.default.trashItem(
                        at: URL(fileURLWithPath: path),
                        resultingItemURL: &resultingURL
                    )
                    movedPaths.append(path)
                } catch {
                    failures.append("\(path): \(error.localizedDescription)")
                }
            }

            return CleanupResult(movedPaths: movedPaths, failures: failures)
        }.value
    }

    private static func addRoot(
        _ path: String,
        engine: BeagleXCleanerItem.ScanEngine,
        rule: OSXClearRule?,
        to roots: inout [String: ScanRoot],
        homePath: String
    ) {
        guard let path = normalizePath(path), isSafeRoot(path, homePath: homePath) else { return }
        var root = roots[path] ?? ScanRoot(engines: [], rules: [])
        root.engines.insert(engine)
        if let rule { root.rules.insert(rule) }
        roots[path] = root
    }

    private static func addFile(
        _ url: URL,
        scanRoots: [String: ScanRoot],
        homePath: String,
        to itemsByPath: inout [String: BeagleXCleanerItem]
    ) {
        let path = url.standardizedFileURL.path
        guard itemsByPath[path] == nil,
              isSafeFile(path, homePath: homePath),
              let values = try? url.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey, .isPackageKey, .fileSizeKey, .contentModificationDateKey]),
              values.isRegularFile == true,
              values.isSymbolicLink != true,
              values.isPackage != true else {
            return
        }

        var matchingRoots: [ScanRoot] = []
        var ancestorPath = path
        while isPath(ancestorPath, inside: homePath) {
            if let root = scanRoots[ancestorPath] {
                matchingRoots.append(root)
            }
            guard ancestorPath != homePath else { break }
            ancestorPath = URL(fileURLWithPath: ancestorPath).deletingLastPathComponent().path
        }
        guard !matchingRoots.isEmpty else { return }

        let fileExtension = url.pathExtension.lowercased()
        let engines = matchingRoots.reduce(into: Set<BeagleXCleanerItem.ScanEngine>()) {
            $0.formUnion($1.engines)
        }
        let rules = Set(matchingRoots.flatMap(\.rules))
        let safetyLevel = rules.map(\.safetyLevel).max() ?? .manualReview
        let caution = Set(rules.compactMap(\.caution)).sorted().joined(separator: " ")
        itemsByPath[path] = BeagleXCleanerItem(
            id: path,
            name: url.lastPathComponent,
            path: path,
            folderPath: url.deletingLastPathComponent().path,
            fileType: fileExtension.isEmpty ? "No Extension" : ".\(fileExtension)",
            sizeBytes: Int64(values.fileSize ?? 0),
            modifiedDate: values.contentModificationDate ?? .distantPast,
            engines: engines,
            ruleIDs: Set(rules.map(\.id)),
            categories: Set(rules.map(\.category)),
            modules: Set(rules.map(\.module)),
            safetyLevel: safetyLevel,
            caution: caution.isEmpty ? (engines.contains(.mole) ? "Mole scan result; review this path before cleanup." : nil) : caution
        )
    }

    private static func isUnchangedRegularFile(_ item: BeagleXCleanerItem) -> Bool {
        let url = URL(fileURLWithPath: item.path)
        guard let values = try? url.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey, .isPackageKey, .fileSizeKey, .contentModificationDateKey]) else {
            return false
        }
        return values.isRegularFile == true
            && values.isSymbolicLink != true
            && values.isPackage != true
            && Int64(values.fileSize ?? -1) == item.sizeBytes
            && values.contentModificationDate == item.modifiedDate
    }

    private static func minimalRoots(_ paths: [String]) -> [String] {
        var roots: [String] = []
        for path in paths.sorted(by: { $0.count < $1.count }) {
            guard !roots.contains(where: { isPath(path, inside: $0) }) else { continue }
            roots.append(path)
        }
        return roots
    }

    private static func expand(_ pattern: String) -> [String] {
        let expanded = NSString(string: pattern).expandingTildeInPath
        let components = URL(fileURLWithPath: expanded).pathComponents
        var paths = ["/"]
        for component in components.dropFirst() {
            if component == "*" {
                paths = paths.flatMap { parent in
                    (try? FileManager.default.contentsOfDirectory(atPath: parent))?.map {
                        URL(fileURLWithPath: parent, isDirectory: true).appendingPathComponent($0).path
                    } ?? []
                }
            } else {
                paths = paths.map { URL(fileURLWithPath: $0, isDirectory: true).appendingPathComponent(component).path }
            }
            if paths.isEmpty { return [] }
        }
        return paths.filter { FileManager.default.fileExists(atPath: $0) }
    }

    private static func normalizePath(_ path: String) -> String? {
        let trimmedPath = path.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedPath.isEmpty else { return nil }
        let expandedPath = NSString(string: trimmedPath).expandingTildeInPath
        guard expandedPath.hasPrefix("/") else { return nil }
        return URL(fileURLWithPath: expandedPath).standardizedFileURL.path
    }

    private static func isSafeRoot(_ path: String, homePath: String) -> Bool {
        let resolvedHomePath = URL(fileURLWithPath: homePath).resolvingSymlinksInPath().standardizedFileURL.path
        let resolvedPath = URL(fileURLWithPath: path).resolvingSymlinksInPath().standardizedFileURL.path
        guard resolvedPath != resolvedHomePath,
              isPath(resolvedPath, inside: resolvedHomePath),
              !isTrashPath(resolvedPath, homePath: resolvedHomePath) else { return false }
        guard let values = try? URL(fileURLWithPath: path).resourceValues(forKeys: [.isSymbolicLinkKey]) else {
            return false
        }
        return values.isSymbolicLink != true
    }

    private static func isSafeFile(_ path: String, homePath: String) -> Bool {
        let resolvedHomePath = URL(fileURLWithPath: homePath).resolvingSymlinksInPath().standardizedFileURL.path
        let resolvedPath = URL(fileURLWithPath: path).resolvingSymlinksInPath().standardizedFileURL.path
        guard isPath(resolvedPath, inside: resolvedHomePath),
              !isTrashPath(resolvedPath, homePath: resolvedHomePath) else { return false }
        guard let values = try? URL(fileURLWithPath: path).resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey, .isPackageKey]) else {
            return false
        }
        return values.isRegularFile == true && values.isSymbolicLink != true && values.isPackage != true
    }

    private static func isTrashPath(_ path: String, homePath: String) -> Bool {
        path == "\(homePath)/.Trash" || path.hasPrefix("\(homePath)/.Trash/")
    }

    private static func isPath(_ path: String, inside rootPath: String) -> Bool {
        path == rootPath || path.hasPrefix(rootPath.hasSuffix("/") ? rootPath : rootPath + "/")
    }
}
