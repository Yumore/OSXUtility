import Foundation

struct ApplicationsSourceSearchService {
    enum Source: String, CaseIterable, Identifiable, Hashable {
        case all
        case macPorts
        case homeBrew
        case appStore
        case repoStore
        case local

        var id: Self { self }

        var title: String {
            switch self {
            case .all: "All"
            case .macPorts: "MacPorts"
            case .homeBrew: "HomeBrew"
            case .appStore: "App Store"
            case .repoStore: "Repo Store"
            case .local: "Local"
            }
        }

        var symbol: String {
            switch self {
            case .all: "square.grid.2x2"
            case .macPorts: "shippingbox"
            case .homeBrew: "mug"
            case .appStore: "bag"
            case .repoStore: "chevron.left.forwardslash.chevron.right"
            case .local: "macbook"
            }
        }
    }

    struct Result: Identifiable, Hashable, Sendable {
        let id: String
        let source: Source
        let name: String
        let subtitle: String
        let version: String?
        let bundleIdentifier: String?
        let packageIdentifier: String?
        let actionURL: URL?
        let sourceInstalled: Bool
        let installedApplication: InstalledApplication?
        let isFreeAppStoreDownload: Bool?
        let developer: String?
        let description: String?

        init(
            id: String,
            source: Source,
            name: String,
            subtitle: String,
            version: String?,
            bundleIdentifier: String?,
            packageIdentifier: String?,
            actionURL: URL?,
            sourceInstalled: Bool,
            installedApplication: InstalledApplication?,
            isFreeAppStoreDownload: Bool? = nil,
            developer: String? = nil,
            description: String? = nil
        ) {
            self.id = id
            self.source = source
            self.name = name
            self.subtitle = subtitle
            self.version = version
            self.bundleIdentifier = bundleIdentifier
            self.packageIdentifier = packageIdentifier
            self.actionURL = actionURL
            self.sourceInstalled = sourceInstalled
            self.installedApplication = installedApplication
            self.isFreeAppStoreDownload = isFreeAppStoreDownload
            self.developer = developer
            self.description = description
        }

        var isInstalled: Bool {
            sourceInstalled || installedApplication != nil
        }

        func matching(_ application: InstalledApplication?) -> Result {
            Result(
                id: id,
                source: source,
                name: name,
                subtitle: subtitle,
                version: version,
                bundleIdentifier: bundleIdentifier,
                packageIdentifier: packageIdentifier,
                actionURL: actionURL,
                sourceInstalled: sourceInstalled,
                installedApplication: application,
                isFreeAppStoreDownload: isFreeAppStoreDownload,
                developer: developer,
                description: description
            )
        }

        func withSourceInstalled(_ isInstalled: Bool) -> Result {
            Result(
                id: id,
                source: source,
                name: name,
                subtitle: subtitle,
                version: version,
                bundleIdentifier: bundleIdentifier,
                packageIdentifier: packageIdentifier,
                actionURL: actionURL,
                sourceInstalled: isInstalled,
                installedApplication: installedApplication,
                isFreeAppStoreDownload: isFreeAppStoreDownload,
                developer: developer,
                description: description
            )
        }
    }

    struct Response: Sendable {
        let results: [Result]
        let errors: [String]
    }

    static func matchingInstalledApplications(
        in results: [Result],
        applications: [InstalledApplication],
        caskCatalog: [HomebrewCaskRelease]
    ) -> [Result] {
        results.map { result in
            result.matching(installedApplication(
                for: result,
                among: applications,
                caskCatalog: caskCatalog
            ))
        }
        .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    private static func installedApplication(
        for result: Result,
        among applications: [InstalledApplication],
        caskCatalog: [HomebrewCaskRelease]
    ) -> InstalledApplication? {
        switch result.source {
        case .macPorts:
            return applications.first { $0.portName == result.packageIdentifier }
        case .homeBrew:
            if let identifier = result.bundleIdentifier?.lowercased(), !identifier.isEmpty,
               let match = applications.first(where: { $0.bundleIdentifier?.lowercased() == identifier }) {
                return match
            }
            guard let cask = caskCatalog.first(where: { $0.token == result.packageIdentifier }) else { return nil }
            return applications.first { application in
                cask.appFilenames.contains(application.fileName)
                    || application.bundleIdentifier.map { cask.bundleIdentifiers.contains($0.lowercased()) } == true
            }
        case .appStore:
            guard let identifier = result.bundleIdentifier?.lowercased(), !identifier.isEmpty else { return nil }
            return applications.first {
                $0.hasAppStoreReceipt && $0.bundleIdentifier?.lowercased() == identifier
            }
        case .repoStore:
            let repoName = result.name.split(separator: "/").last.map(String.init) ?? result.name
            let normalizedRepoName = normalize(repoName)
            return applications.first { normalize($0.name) == normalizedRepoName }
        case .all, .local:
            return nil
        }
    }

    private static func normalize(_ name: String) -> String {
        String(name.lowercased().filter { $0.isLetter || $0.isNumber })
    }

    private static let session: URLSession = {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.timeoutIntervalForRequest = 25
        configuration.timeoutIntervalForResource = 35
        return URLSession(configuration: configuration)
    }()

    static func search(query: String, source: Source) async -> Response {
        let sources: [Source] = source == .all ? [.homeBrew, .appStore, .repoStore] : [source]
        var results: [Result] = []
        var errors: [String] = []

        await withTaskGroup(of: (Source, Swift.Result<[Result], Error>).self) { group in
            for item in sources {
                group.addTask {
                    do {
                        return (item, .success(try await search(query: query, source: item)))
                    } catch {
                        return (item, .failure(error))
                    }
                }
            }

            for await (item, response) in group {
                switch response {
                case .success(let items): results.append(contentsOf: items)
                case .failure(let error): errors.append("\(item.title): \(error.localizedDescription)")
                }
            }
        }

        let uniqueResults = Dictionary(grouping: results, by: \.id).compactMap { $0.value.first }
        return Response(
            results: uniqueResults.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending },
            errors: errors.sorted()
        )
    }

    private static func search(query: String, source: Source) async throws -> [Result] {
        switch source {
        case .homeBrew:
            return try await searchHomebrew(query: query)
        case .appStore:
            return try await searchAppStore(query: query)
        case .repoStore:
            return try await searchKomiStore(query: query)
        case .all, .macPorts, .local:
            return []
        }
    }

    private static func searchHomebrew(query: String) async throws -> [Result] {
        let releases = try await HomebrewCaskCatalog.load()
        let installedCaskTokens = await HomebrewCaskCatalog.installedTokens()
        let matchingReleases = await HomebrewCaskCatalog.search(query: query, in: releases, limit: 40)
        return matchingReleases.map { release in
            return Result(
                id: "homebrew:\(release.token)",
                source: .homeBrew,
                name: release.name.isEmpty ? release.token : release.name,
                subtitle: release.description.isEmpty ? release.token : release.description,
                version: release.version,
                bundleIdentifier: release.bundleIdentifiers.sorted().first,
                packageIdentifier: release.token,
                actionURL: release.homepage,
                sourceInstalled: installedCaskTokens.contains(release.token),
                installedApplication: nil,
                developer: release.homepage?.host,
                description: release.description
            )
        }
    }

    private static func searchAppStore(query: String) async throws -> [Result] {
        var components = URLComponents(string: "https://itunes.apple.com/search")!
        let region = UserDefaults.standard.string(forKey: "applicationUpdateStoreRegion") ?? "us"
        components.queryItems = [
            URLQueryItem(name: "term", value: query),
            URLQueryItem(name: "entity", value: "macSoftware"),
            URLQueryItem(name: "media", value: "software"),
            URLQueryItem(name: "country", value: region),
            URLQueryItem(name: "limit", value: "40")
        ]
        let response: AppStoreSearchResponse = try await fetch(components.url!)
        return response.results.map { item in
            Result(
                id: "appstore:\(item.trackId)",
                source: .appStore,
                name: item.trackName,
                subtitle: item.artistName ?? "App Store",
                version: item.version,
                bundleIdentifier: item.bundleId,
                packageIdentifier: String(item.trackId),
                actionURL: item.trackViewUrl.flatMap(URL.init(string:)),
                sourceInstalled: false,
                installedApplication: nil,
                isFreeAppStoreDownload: item.trackPrice.map { $0 == 0 },
                developer: item.artistName,
                description: item.description
            )
        }
    }

    private static func searchKomiStore(query: String) async throws -> [Result] {
        var components = URLComponents(string: "https://api.github-store.org/v1/search")!
        components.queryItems = [
            URLQueryItem(name: "q", value: query),
            URLQueryItem(name: "platform", value: "macos"),
            URLQueryItem(name: "limit", value: "40")
        ]
        let response: KomiStoreSearchResponse = try await fetch(components.url!)
        return response.items.compactMap { repository in
            guard repository.hasInstallersMacos else { return nil }
            let subtitle = repository.description.flatMap { description in
                description.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : description
            }
                ?? "GitHub Releases · \(repository.stargazersCount) stars"
            return Result(
                id: "komi:\(repository.fullName)",
                source: .repoStore,
                name: repository.fullName,
                subtitle: subtitle,
                version: repository.platformReleases?["macos"]?.tag ?? repository.latestReleaseTag,
                bundleIdentifier: nil,
                packageIdentifier: repository.fullName,
                actionURL: URL(string: repository.releasesUrl),
                sourceInstalled: false,
                installedApplication: nil,
                developer: repository.fullName.split(separator: "/").first.map(String.init),
                description: repository.description
            )
        }
    }

    private static func fetch<Response: Decodable>(_ url: URL) async throws -> Response {
        var request = URLRequest(url: url)
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.setValue("OSXUtility", forHTTPHeaderField: "User-Agent")
        let (data, response) = try await session.data(for: request)
        guard let response = response as? HTTPURLResponse,
              (200..<300).contains(response.statusCode) else {
            throw NSError(
                domain: "OSXUtility.ApplicationsSearch",
                code: 1,
                userInfo: [NSLocalizedDescriptionKey: "The source did not return search results."]
            )
        }
        return try JSONDecoder().decode(Response.self, from: data)
    }

    private struct AppStoreSearchResponse: Decodable {
        let results: [AppStoreSearchItem]
    }

    private struct AppStoreSearchItem: Decodable {
        let trackId: Int
        let trackName: String
        let bundleId: String?
        let version: String?
        let artistName: String?
        let description: String?
        let trackViewUrl: String?
        let trackPrice: Double?
    }

    private struct KomiStoreSearchResponse: Decodable {
        let items: [KomiStoreRepository]
    }

    private struct KomiStoreRepository: Decodable {
        let fullName: String
        let description: String?
        let stargazersCount: Int
        let releasesUrl: String
        let latestReleaseTag: String?
        let hasInstallersMacos: Bool
        let platformReleases: [String: KomiStorePlatformRelease]?
    }

    private struct KomiStorePlatformRelease: Decodable {
        let tag: String
    }
}
