import Foundation

struct HomebrewCaskRelease: Hashable, Sendable {
    let token: String
    let name: String
    let description: String
    let version: String
    let appFilenames: Set<String>
    let bundleIdentifiers: Set<String>
    let homepage: URL?

    func matchScore(for application: InstalledApplication) -> Int {
        if let identifier = application.bundleIdentifier?.lowercased(),
           bundleIdentifiers.contains(identifier) {
            return 2
        }
        return appFilenames.contains(application.fileName) ? 1 : 0
    }
}

struct HomebrewCaskCatalog {
    private static let catalogURL = URL(string: "https://formulae.brew.sh/api/cask.json")!
    private static let cacheLifetime: TimeInterval = 12 * 60 * 60
    private static let maximumCatalogSize = 100 * 1024 * 1024

    static func load(forceRefresh: Bool = false) async throws -> [HomebrewCaskRelease] {
        let cachedCatalog = await Task.detached(priority: .utility) {
            readCachedCatalog()
        }.value
        if !forceRefresh, let fresh = cachedCatalog.fresh { return fresh }

        do {
            var request = URLRequest(url: catalogURL)
            request.timeoutInterval = 90
            request.setValue("application/json", forHTTPHeaderField: "Accept")
            let (data, response) = try await URLSession.shared.data(for: request)
            guard let response = response as? HTTPURLResponse,
                  (200..<300).contains(response.statusCode),
                  data.count <= maximumCatalogSize else {
                throw NSError(
                    domain: "OSXUtility.HomebrewCaskCatalog",
                    code: 1,
                    userInfo: [NSLocalizedDescriptionKey: "Homebrew did not return a usable Cask catalog."]
                )
            }

            let releases = try await Task.detached(priority: .utility) { try parse(data) }.value
            await Task.detached(priority: .utility) { writeCache(data) }.value
            return releases
        } catch {
            if let stale = cachedCatalog.stale { return stale }
            throw error
        }
    }

    static func search(query: String, in releases: [HomebrewCaskRelease], limit: Int = 40) async -> [HomebrewCaskRelease] {
        await Task.detached(priority: .userInitiated) {
            if let tokens = HomebrewCaskSearchIndex.shared.matchingTokens(
                query: query,
                releases: releases,
                limit: limit
            ) {
                let releasesByToken = Dictionary(uniqueKeysWithValues: releases.map { ($0.token, $0) })
                return tokens.compactMap { releasesByToken[$0] }
            }
            return fallbackSearch(query: query, in: releases, limit: limit)
        }.value
    }

    static func preferredBrewCommand() async -> String? {
        await Task.detached(priority: .utility) {
            ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
                .first(where: { FileManager.default.isExecutableFile(atPath: $0) })
        }.value
    }

    static func brewCommand(forInstalledCask token: String) async -> String? {
        guard isValidToken(token) else { return nil }
        return await Task.detached(priority: .utility) {
            let installations: [(caskroom: String, brew: String)] = [
                ("/opt/homebrew/Caskroom", "/opt/homebrew/bin/brew"),
                ("/usr/local/Caskroom", "/usr/local/bin/brew"),
                (AnnexHomebrewManager.caskroomDirectory.path, AnnexHomebrewManager.brewExecutable.path)
            ]
            for installation in installations {
                let caskDirectory = URL(fileURLWithPath: installation.caskroom, isDirectory: true)
                    .appendingPathComponent(token, isDirectory: true)
                guard let values = try? caskDirectory.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey]),
                      values.isDirectory == true,
                      values.isSymbolicLink != true else { continue }
                return installation.brew
            }
            return nil
        }.value
    }

    static func match(for application: InstalledApplication, in releases: [HomebrewCaskRelease]) -> HomebrewCaskRelease? {
        let matches = releases
            .map { ($0, $0.matchScore(for: application)) }
            .filter { $0.1 > 0 && !$0.0.appFilenames.isEmpty }
            .sorted { $0.1 > $1.1 }
        guard let first = matches.first,
              matches.dropFirst().first?.1 != first.1 else {
            return nil
        }
        return first.0
    }

    static func installedTokens() async -> Set<String> {
        await Task.detached(priority: .utility) {
            let fileManager = FileManager.default
            let roots = [
                "/opt/homebrew/Caskroom",
                "/usr/local/Caskroom",
                AnnexHomebrewManager.caskroomDirectory.path
            ]
            var tokens = Set<String>()
            for root in roots {
                let rootURL = URL(fileURLWithPath: root, isDirectory: true)
                guard let entries = try? fileManager.contentsOfDirectory(
                    at: rootURL,
                    includingPropertiesForKeys: [.isDirectoryKey, .isSymbolicLinkKey],
                    options: [.skipsHiddenFiles]
                ) else { continue }
                for entry in entries {
                    guard isValidToken(entry.lastPathComponent),
                          let values = try? entry.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey]),
                          values.isDirectory == true,
                          values.isSymbolicLink != true else { continue }
                    tokens.insert(entry.lastPathComponent)
                }
            }
            return tokens
        }.value
    }

    static func isValidToken(_ token: String) -> Bool {
        let allowed = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._+-")
        return !token.isEmpty && token.unicodeScalars.allSatisfy { allowed.contains($0) }
    }

    private static func parse(_ data: Data) throws -> [HomebrewCaskRelease] {
        guard let objects = try JSONSerialization.jsonObject(with: data) as? [[String: Any]] else {
            throw NSError(
                domain: "OSXUtility.HomebrewCaskCatalog",
                code: 2,
                userInfo: [NSLocalizedDescriptionKey: "Homebrew returned an unrecognized Cask catalog format."]
            )
        }

        return objects.compactMap { object in
            guard let token = object["token"] as? String,
                  isValidToken(token),
                  let version = object["version"] as? String else {
                return nil
            }

            let name = (object["name"] as? [String])?.first ?? token
            let description = object["desc"] as? String ?? ""

            let artifacts = object["artifacts"] as? [[String: Any]] ?? []
            var filenames = Set<String>()
            var identifiers = Set<String>()
            for artifact in artifacts {
                if let appArtifact = artifact["app"] {
                    let values = strings(appArtifact)
                    if let path = values.first {
                        filenames.insert(URL(fileURLWithPath: path).lastPathComponent.lowercased())
                    }
                }
                for key in ["uninstall", "zap"] {
                    guard let actions = artifact[key] as? [[String: Any]] else { continue }
                    for action in actions {
                        for itemKey in ["quit", "trash"] {
                            if let value = action[itemKey] {
                                identifiers.formUnion(strings(value).map { $0.lowercased() })
                            }
                        }
                    }
                }
            }

            let homepage = (object["homepage"] as? String).flatMap(URL.init(string:))
            return HomebrewCaskRelease(
                token: token,
                name: name,
                description: description,
                version: version,
                appFilenames: filenames,
                bundleIdentifiers: normalizedIdentifiers(identifiers),
                homepage: homepage
            )
        }
    }

    private static func strings(_ value: Any) -> [String] {
        if let string = value as? String { return [string] }
        if let values = value as? [Any] { return values.flatMap(strings) }
        if let values = value as? [String: Any] { return values.values.flatMap(strings) }
        return []
    }

    private static func normalizedIdentifiers(_ values: Set<String>) -> Set<String> {
        Set(values.map { value in
            let leaf = URL(fileURLWithPath: value).lastPathComponent
            return leaf.lowercased().hasSuffix(".plist") ? String(leaf.dropLast(".plist".count)) : leaf.lowercased()
        })
    }

    private static func fallbackSearch(query: String, in releases: [HomebrewCaskRelease], limit: Int) -> [HomebrewCaskRelease] {
        let normalizedQuery = query.folding(options: [.diacriticInsensitive, .caseInsensitive], locale: .current)
        let queryTerms = normalizedQuery.split(whereSeparator: { !$0.isLetter && !$0.isNumber }).map(String.init)
        guard !queryTerms.isEmpty else { return [] }

        return releases.compactMap { release -> (HomebrewCaskRelease, Int)? in
            let token = release.token.folding(options: [.diacriticInsensitive, .caseInsensitive], locale: .current)
            let name = release.name.folding(options: [.diacriticInsensitive, .caseInsensitive], locale: .current)
            let searchableText = ([release.token, release.name, release.description]
                + Array(release.appFilenames)
                + Array(release.bundleIdentifiers))
                .joined(separator: " ")
                .folding(options: [.diacriticInsensitive, .caseInsensitive], locale: .current)
            guard queryTerms.allSatisfy({ searchableText.localizedStandardContains($0) }) else { return nil }

            let score: Int
            if token == normalizedQuery { score = 1_000 }
            else if token.hasPrefix(normalizedQuery) { score = 800 }
            else if name.hasPrefix(normalizedQuery) { score = 700 }
            else if token.localizedStandardContains(normalizedQuery) { score = 600 }
            else if name.localizedStandardContains(normalizedQuery) { score = 500 }
            else { score = 100 }
            return (release, score)
        }
        .sorted {
            if $0.1 != $1.1 { return $0.1 > $1.1 }
            return $0.0.name.localizedStandardCompare($1.0.name) == .orderedAscending
        }
        .prefix(max(1, limit))
        .map(\.0)
    }

    private static func readCachedCatalog() -> (fresh: [HomebrewCaskRelease]?, stale: [HomebrewCaskRelease]?) {
        guard let cacheURL = cacheFileURL,
              let attributes = try? FileManager.default.attributesOfItem(atPath: cacheURL.path),
              let modified = attributes[.modificationDate] as? Date,
              let data = try? Data(contentsOf: cacheURL),
              data.count <= maximumCatalogSize,
              let releases = try? parse(data) else {
            return (nil, nil)
        }
        let fresh = Date().timeIntervalSince(modified) < cacheLifetime ? releases : nil
        return (fresh, releases)
    }

    private static func writeCache(_ data: Data) {
        guard let cacheURL = cacheFileURL else { return }
        try? FileManager.default.createDirectory(
            at: cacheURL.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        try? data.write(to: cacheURL, options: .atomic)
    }

    private static var cacheFileURL: URL? {
        FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first?
            .appendingPathComponent("com.yumore.OSXUtility", isDirectory: true)
            .appendingPathComponent("homebrew-cask-catalog.json")
    }
}
