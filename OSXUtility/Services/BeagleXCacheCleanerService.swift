import Foundation

struct BeagleXCacheCleanerService {
    struct CacheRoot: Hashable, Sendable {
        let path: String
        let caution: String?
    }

    struct CleanupResult: Sendable {
        let movedPaths: [String]
        let failures: [String]
    }

    private struct ScanRoot {
        var engines: Set<BeagleXCleanerItem.ScanEngine>
        var caution: String?
    }

    private let fileManager = FileManager.default

    private var homePath: String {
        fileManager.homeDirectoryForCurrentUser.standardizedFileURL.path
    }

    private var definitions: [(id: String, name: String, path: String, caution: String?)] {
        [
            ("all-user-caches", "All User Application Caches", "~/Library/Caches/*", "Quit the related app before removing cache files; apps may be using them."),
            ("user-logs", "Application Logs", "~/Library/Logs/*", "Logs can help troubleshoot app problems."),
            ("xcode-simulator-cache", "Xcode Simulator Caches", "~/Library/Developer/CoreSimulator/Caches/*", "Quit Xcode and Simulator before removing these files."),
            ("homebrew-downloads", "Homebrew Downloads", "~/Library/Caches/Homebrew/downloads/*", nil),
            ("mail-downloads-container", "Mail Downloads", "~/Library/Containers/com.apple.mail/Data/Library/Mail Downloads/*", "Downloaded attachments may be the only local copy."),
            ("mail-downloads", "Mail Downloads", "~/Library/Mail Downloads/*", "Downloaded attachments may be the only local copy."),
            ("xcode-derived", "Xcode DerivedData", "~/Library/Developer/Xcode/DerivedData/*", nil),
            ("xcode-archives", "Xcode Archives", "~/Library/Developer/Xcode/Archives/*", "Archives can contain release builds and dSYMs."),
            ("swiftpm", "Swift Package Manager", "~/Library/Caches/org.swift.swiftpm/*", nil),
            ("cocoapods", "CocoaPods cache", "~/Library/Caches/CocoaPods/*", nil),
            ("npm", "npm cache", "~/.npm/_cacache/*", nil),
            ("yarn", "Yarn cache", "~/Library/Caches/Yarn/*", nil),
            ("pnpm", "pnpm cache", "~/Library/pnpm/store/*", nil),
            ("gradle", "Gradle cache", "~/.gradle/caches/*", nil),
            ("maven", "Maven cache", "~/.m2/repository/*", nil),
            ("docker-logs", "Docker logs", "~/Library/Containers/com.docker.docker/Data/log/*", nil),
            ("chrome", "Chrome cache", "~/Library/Caches/Google/Chrome/*", nil),
            ("chrome-profile", "Chrome profile cache", "~/Library/Application Support/Google/Chrome/Default/Cache/*", nil),
            ("safari", "Safari cache", "~/Library/Caches/com.apple.Safari/*", nil),
            ("firefox", "Firefox cache", "~/Library/Caches/Firefox/Profiles/*", nil),
            ("arc", "Arc cache", "~/Library/Caches/company.thebrowser.Browser/*", nil),
            ("edge", "Edge cache", "~/Library/Caches/Microsoft Edge/*", nil),
            ("brave", "Brave cache", "~/Library/Caches/BraveSoftware/*", nil),
            ("opera", "Opera cache", "~/Library/Caches/com.operasoftware.Opera/*", nil),
            ("quicktime", "QuickTime cache", "~/Library/Caches/com.apple.QuickTimePlayerX/*", nil),
            ("quicklook", "Quick Look thumbnails", "~/Library/Caches/com.apple.QuickLook.thumbnailcache/*", nil),
            ("music", "Music app cache", "~/Library/Caches/com.apple.Music/*", nil),
            ("vlc", "VLC cache", "~/Library/Caches/org.videolan.vlc/*", nil),
            ("slack", "Slack cache", "~/Library/Application Support/Slack/Cache/*", nil),
            ("discord", "Discord cache", "~/Library/Application Support/discord/Cache/*", nil),
            ("spotify", "Spotify cache", "~/Library/Caches/com.spotify.client/*", nil),
            ("telegram", "Telegram cache", "~/Library/Caches/org.telegram.desktop/*", nil),
            ("vscode", "VS Code cache", "~/Library/Caches/com.microsoft.VSCode/*", nil),
            ("jetbrains", "JetBrains caches", "~/Library/Caches/JetBrains/*", nil),
            ("zoom", "Zoom cache", "~/Library/Caches/us.zoom.xos/*", nil),
            ("teams", "Microsoft Teams cache", "~/Library/Caches/com.microsoft.teams/*", nil),
            ("notion", "Notion cache", "~/Library/Caches/notion.id/*", nil),
            ("figma", "Figma cache", "~/Library/Caches/com.figma.Desktop/*", nil),
            ("obsidian", "Obsidian cache", "~/Library/Caches/md.obsidian/*", nil)
        ]
    }

    func scanCacheRoots() async -> [CacheRoot] {
        let definitions = definitions
        let homePath = homePath
        return await Task.detached(priority: .utility) {
            definitions.flatMap { definition in
                Self.expand(definition.path).compactMap { path in
                    guard Self.isSafeRoot(path, homePath: homePath) else { return nil }
                    return CacheRoot(path: path, caution: definition.caution)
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
                    caution: root.caution,
                    to: &scanRoots,
                    homePath: homePath
                )
            }
            for path in molePaths {
                Self.addRoot(path, engine: .mole, caution: nil, to: &scanRoots, homePath: homePath)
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
        caution: String?,
        to roots: inout [String: ScanRoot],
        homePath: String
    ) {
        guard let path = normalizePath(path), isSafeRoot(path, homePath: homePath) else { return }
        var root = roots[path] ?? ScanRoot(engines: [], caution: nil)
        root.engines.insert(engine)
        root.caution = root.caution ?? caution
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
        let caution = matchingRoots.compactMap(\.caution).first
        itemsByPath[path] = BeagleXCleanerItem(
            id: path,
            name: url.lastPathComponent,
            path: path,
            folderPath: url.deletingLastPathComponent().path,
            fileType: fileExtension.isEmpty ? "No Extension" : ".\(fileExtension)",
            sizeBytes: Int64(values.fileSize ?? 0),
            modifiedDate: values.contentModificationDate ?? .distantPast,
            engines: engines,
            caution: caution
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
        guard expanded.hasSuffix("/*") else {
            return FileManager.default.fileExists(atPath: expanded) ? [expanded] : []
        }
        let parent = String(expanded.dropLast(2))
        return (try? FileManager.default.contentsOfDirectory(atPath: parent))?.map {
            URL(fileURLWithPath: parent, isDirectory: true).appendingPathComponent($0).path
        } ?? []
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
