import Foundation

struct BeagleXCacheCleanerService {
    private let home = FileManager.default.homeDirectoryForCurrentUser.path

    private var definitions: [(id: String, name: String, category: BeagleXCleanerItem.Category, path: String, caution: String?)] {
        let entries: [(String, String, BeagleXCleanerItem.Category, String, String?)] = [
            ("xcode-derived", "Xcode DerivedData", .developer, "~/Library/Developer/Xcode/DerivedData/*", nil),
            ("xcode-archives", "Xcode Archives", .developer, "~/Library/Developer/Xcode/Archives/*", "Archives can contain release builds and dSYMs."),
            ("swiftpm", "Swift Package Manager", .developer, "~/Library/Caches/org.swift.swiftpm/*", nil),
            ("cocoapods", "CocoaPods cache", .developer, "~/Library/Caches/CocoaPods/*", nil),
            ("npm", "npm cache", .developer, "~/.npm/_cacache/*", nil),
            ("yarn", "Yarn cache", .developer, "~/Library/Caches/Yarn/*", nil),
            ("pnpm", "pnpm cache", .developer, "~/Library/pnpm/store/*", nil),
            ("gradle", "Gradle cache", .developer, "~/.gradle/caches/*", nil),
            ("maven", "Maven cache", .developer, "~/.m2/repository/*", nil),
            ("docker-logs", "Docker logs", .developer, "~/Library/Containers/com.docker.docker/Data/log/*", nil),
            ("chrome", "Chrome cache", .browser, "~/Library/Caches/Google/Chrome/*", nil),
            ("chrome-profile", "Chrome profile cache", .browser, "~/Library/Application Support/Google/Chrome/Default/Cache/*", nil),
            ("safari", "Safari cache", .browser, "~/Library/Caches/com.apple.Safari/*", nil),
            ("firefox", "Firefox cache", .browser, "~/Library/Caches/Firefox/Profiles/*", nil),
            ("arc", "Arc cache", .browser, "~/Library/Caches/company.thebrowser.Browser/*", nil),
            ("edge", "Edge cache", .browser, "~/Library/Caches/Microsoft Edge/*", nil),
            ("brave", "Brave cache", .browser, "~/Library/Caches/BraveSoftware/*", nil),
            ("opera", "Opera cache", .browser, "~/Library/Caches/com.operasoftware.Opera/*", nil),
            ("quicktime", "QuickTime cache", .media, "~/Library/Caches/com.apple.QuickTimePlayerX/*", nil),
            ("quicklook", "Quick Look thumbnails", .media, "~/Library/Caches/com.apple.QuickLook.thumbnailcache/*", nil),
            ("music", "Music app cache", .media, "~/Library/Caches/com.apple.Music/*", nil),
            ("vlc", "VLC cache", .media, "~/Library/Caches/org.videolan.vlc/*", nil),
            ("slack", "Slack cache", .application, "~/Library/Application Support/Slack/Cache/*", nil),
            ("discord", "Discord cache", .application, "~/Library/Application Support/discord/Cache/*", nil),
            ("spotify", "Spotify cache", .application, "~/Library/Caches/com.spotify.client/*", nil),
            ("telegram", "Telegram cache", .application, "~/Library/Caches/org.telegram.desktop/*", nil),
            ("vscode", "VS Code cache", .application, "~/Library/Caches/com.microsoft.VSCode/*", nil),
            ("jetbrains", "JetBrains caches", .application, "~/Library/Caches/JetBrains/*", nil),
            ("zoom", "Zoom cache", .application, "~/Library/Caches/us.zoom.xos/*", nil),
            ("teams", "Microsoft Teams cache", .application, "~/Library/Caches/com.microsoft.teams/*", nil),
            ("notion", "Notion cache", .application, "~/Library/Caches/notion.id/*", nil),
            ("figma", "Figma cache", .application, "~/Library/Caches/com.figma.Desktop/*", nil),
            ("obsidian", "Obsidian cache", .application, "~/Library/Caches/md.obsidian/*", nil)
        ]
        return entries.map { ($0.0, $0.1, $0.2, $0.3, $0.4) }
    }

    func inventory() async -> [BeagleXCleanerItem] {
        await Task.detached(priority: .utility) {
            definitions.flatMap { definition in
                expand(definition.path).map { path in
                    BeagleXCleanerItem(
                        id: "\(definition.id):\(path)",
                        name: definition.name,
                        category: definition.category,
                        path: path,
                        caution: definition.caution,
                        sizeBytes: directorySize(at: path)
                    )
                }
            }
            .filter { $0.sizeBytes > 0 }
            .sorted { $0.sizeBytes > $1.sizeBytes }
        }.value
    }

    func moveToTrash(_ item: BeagleXCleanerItem) throws {
        let url = URL(fileURLWithPath: item.path).standardizedFileURL
        let homeRoot = URL(fileURLWithPath: home).standardizedFileURL.path + "/"
        guard url.path.hasPrefix(homeRoot),
              definitions.contains(where: { expand($0.path).contains(url.path) }) else {
            throw CocoaError(.fileWriteNoPermission)
        }
        var resultingURL: NSURL?
        try FileManager.default.trashItem(at: url, resultingItemURL: &resultingURL)
    }

    private func expand(_ pattern: String) -> [String] {
        let expanded = NSString(string: pattern).expandingTildeInPath
        guard expanded.hasSuffix("/*") else {
            return FileManager.default.fileExists(atPath: expanded) ? [expanded] : []
        }
        let parent = String(expanded.dropLast(2))
        return (try? FileManager.default.contentsOfDirectory(atPath: parent))?.map {
            URL(fileURLWithPath: parent, isDirectory: true).appendingPathComponent($0).path
        } ?? []
    }

    private func directorySize(at path: String) -> Int64 {
        let url = URL(fileURLWithPath: path)
        guard let enumerator = FileManager.default.enumerator(at: url, includingPropertiesForKeys: [.fileSizeKey]) else { return 0 }
        var total: Int64 = 0
        for case let file as URL in enumerator {
            total += Int64((try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0)
        }
        return total
    }
}
