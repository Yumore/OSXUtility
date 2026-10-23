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

    struct Result: Identifiable, Hashable {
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
                installedApplication: application
            )
        }
    }

    struct Response {
        let results: [Result]
        let errors: [String]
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
            return try await searchGitHub(query: query)
        case .all, .macPorts, .local:
            return []
        }
    }

    private static func searchHomebrew(query: String) async throws -> [Result] {
        let releases = try await HomebrewCaskCatalog.load()
        return releases.compactMap { release in
            let haystack = ([release.token, release.name, release.description]
                + Array(release.appFilenames)
                + Array(release.bundleIdentifiers))
                .joined(separator: " ")
            guard haystack.localizedCaseInsensitiveContains(query) else { return nil }
            return Result(
                id: "homebrew:\(release.token)",
                source: .homeBrew,
                name: release.name.isEmpty ? release.token : release.name,
                subtitle: release.description.isEmpty ? release.token : release.description,
                version: release.version,
                bundleIdentifier: release.bundleIdentifiers.sorted().first,
                packageIdentifier: release.token,
                actionURL: release.homepage,
                sourceInstalled: HomebrewCaskCatalog.isInstalled(release.token),
                installedApplication: nil
            )
        }
        .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
        .prefix(40)
        .map { $0 }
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
                packageIdentifier: nil,
                actionURL: item.trackViewUrl.flatMap(URL.init(string:)),
                sourceInstalled: false,
                installedApplication: nil
            )
        }
    }

    private static func searchGitHub(query: String) async throws -> [Result] {
        var components = URLComponents(string: "https://api.github.com/search/repositories")!
        components.queryItems = [
            URLQueryItem(name: "q", value: "\(query) macOS in:name,description,readme"),
            URLQueryItem(name: "sort", value: "stars"),
            URLQueryItem(name: "per_page", value: "30")
        ]
        let response: GitHubRepositorySearchResponse = try await fetch(components.url!)
        let repositories = Array(response.items.prefix(8))
        var releases: [(GitHubRepository, GitHubRelease)] = []
        await withTaskGroup(of: (GitHubRepository, GitHubRelease?).self) { group in
            for repository in repositories {
                group.addTask {
                    let releaseURL = URL(string: "https://api.github.com/repos/\(repository.fullName)/releases/latest")!
                    let release: GitHubRelease? = try? await fetch(releaseURL)
                    return (repository, release)
                }
            }
            for await (repository, release) in group {
                if let release {
                    releases.append((repository, release))
                }
            }
        }

        return releases.map { repository, release in
            Result(
                id: "github:\(repository.fullName)",
                source: .repoStore,
                name: repository.fullName,
                subtitle: repository.description ?? "GitHub Releases · \(repository.stars) stars",
                version: release.name?.isEmpty == false ? release.name : release.tagName,
                bundleIdentifier: nil,
                packageIdentifier: repository.fullName,
                actionURL: URL(string: release.htmlURL),
                sourceInstalled: false,
                installedApplication: nil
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
        let trackViewUrl: String?
    }

    private struct GitHubRepositorySearchResponse: Decodable {
        let items: [GitHubRepository]
    }

    private struct GitHubRepository: Decodable, Sendable {
        let fullName: String
        let description: String?
        let stars: Int

        enum CodingKeys: String, CodingKey {
            case fullName = "full_name"
            case description
            case stars = "stargazers_count"
        }
    }

    private struct GitHubRelease: Decodable, Sendable {
        let tagName: String
        let name: String?
        let htmlURL: String

        enum CodingKeys: String, CodingKey {
            case tagName = "tag_name"
            case name
            case htmlURL = "html_url"
        }
    }
}
