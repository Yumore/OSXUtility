import Combine
import Foundation

@MainActor
final class FinderUninstallCoordinator: ObservableObject {
    @Published private(set) var request: FinderUninstallRequest?

    func receive(_ url: URL) {
        guard url.scheme == "osxutility", url.host == "uninstall",
              let queryItems = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems else { return }
        let paths = queryItems
            .filter { $0.name == "path" }
            .compactMap(\.value)
            .filter { $0.hasPrefix("/") }
            .map { URL(fileURLWithPath: $0).standardizedFileURL.path }
        let uniquePaths = Array(NSOrderedSet(array: paths)) as? [String] ?? paths
        guard !uniquePaths.isEmpty else { return }
        request = FinderUninstallRequest(applicationPaths: uniquePaths)
    }

    func consumeRequest(id: UUID) -> FinderUninstallRequest? {
        guard let request, request.id == id else { return nil }
        self.request = nil
        return request
    }
}
