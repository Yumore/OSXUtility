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
        if !forceRefresh, let cached = readCache() {
            return cached
        }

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

        let releases = try parse(data)
        writeCache(data)
        return releases
    }

    static func match(for application: InstalledApplication, in releases: [HomebrewCaskRelease]) -> HomebrewCaskRelease? {
        let matches = releases
            .map { ($0, $0.matchScore(for: application)) }
            .filter { $0.1 > 0 }
            .sorted { $0.1 > $1.1 }
        guard let first = matches.first,
              matches.dropFirst().first?.1 != first.1 else {
            return nil
        }
        return first.0
    }

    static func isInstalled(_ token: String) -> Bool {
        guard isValidToken(token) else { return false }
        let roots = ["/opt/homebrew/Caskroom", "/usr/local/Caskroom"]
        return roots.contains { FileManager.default.fileExists(atPath: URL(fileURLWithPath: $0).appendingPathComponent(token).path) }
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

            guard !filenames.isEmpty else { return nil }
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

    private static func readCache() -> [HomebrewCaskRelease]? {
        guard let cacheURL = cacheFileURL,
              let attributes = try? FileManager.default.attributesOfItem(atPath: cacheURL.path),
              let modified = attributes[.modificationDate] as? Date,
              Date().timeIntervalSince(modified) < cacheLifetime,
              let data = try? Data(contentsOf: cacheURL),
              data.count <= maximumCatalogSize else {
            return nil
        }
        return try? parse(data)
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
