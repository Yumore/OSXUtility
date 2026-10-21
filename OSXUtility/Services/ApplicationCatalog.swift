import Foundation

/// Discovers app bundles and asks the local MacPorts registry which ones it owns.
/// Its configuration is immutable, so calls may safely run on a background queue.
final class ApplicationCatalog: @unchecked Sendable {
    private let applicationsURL: URL
    private let portCommand: String

    init(
        applicationsURL: URL = URL(fileURLWithPath: "/Applications", isDirectory: true),
        portCommand: String = "/opt/local/bin/port"
    ) {
        self.applicationsURL = applicationsURL
        self.portCommand = portCommand
    }

    func scan() async throws -> [InstalledApplication] {
        try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                do {
                    continuation.resume(returning: try self.scanSynchronously())
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
    }

    private func scanSynchronously() throws -> [InstalledApplication] {
        let fileManager = FileManager.default
        guard let enumerator = fileManager.enumerator(
            at: applicationsURL,
            includingPropertiesForKeys: [.isPackageKey],
            options: [.skipsHiddenFiles, .skipsPackageDescendants]
        ) else {
            throw CocoaError(.fileReadUnknown)
        }

        var applicationURLs: [URL] = []
        for case let url as URL in enumerator where url.pathExtension.lowercased() == "app" {
            applicationURLs.append(url)
            enumerator.skipDescendants()
        }

        let ownershipPaths = applicationURLs.compactMap { url -> String? in
            let infoURL = url.resolvingSymlinksInPath()
                .appendingPathComponent("Contents/Info.plist")
            return fileManager.fileExists(atPath: infoURL.path) ? infoURL.path : nil
        }
        let owners = try resolveOwners(for: Array(Set(ownershipPaths)).sorted())

        return applicationURLs.map { url in
            let bundle = Bundle(url: url)
            let name = (bundle?.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String)
                ?? (bundle?.object(forInfoDictionaryKey: "CFBundleName") as? String)
                ?? url.deletingPathExtension().lastPathComponent
            let version = (bundle?.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String)
                ?? (bundle?.object(forInfoDictionaryKey: "CFBundleVersion") as? String)
            let infoPath = url.resolvingSymlinksInPath()
                .appendingPathComponent("Contents/Info.plist").path

            return InstalledApplication(
                path: url.path,
                name: name,
                bundleVersion: version,
                portName: owners[infoPath]
            )
        }
        .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    private func resolveOwners(for infoPaths: [String]) throws -> [String: String] {
        var owners: [String: String] = [:]
        for start in stride(from: 0, to: infoPaths.count, by: 100) {
            let paths = Array(infoPaths[start..<min(start + 100, infoPaths.count)])
            let output = try runProvides(for: paths)
            let lines = output.components(separatedBy: .newlines)
            for path in paths {
                let prefix = "\(path) is provided by: "
                guard let line = lines.first(where: { $0.hasPrefix(prefix) }) else { continue }
                let owner = String(line.dropFirst(prefix.count))
                    .trimmingCharacters(in: .whitespacesAndNewlines)
                if !owner.isEmpty {
                    owners[path] = owner
                }
            }
        }
        return owners
    }

    private func runProvides(for infoPaths: [String]) throws -> String {
        let process = Process()
        let outputPipe = Pipe()
        let errorPipe = Pipe()
        process.executableURL = URL(fileURLWithPath: portCommand)
        process.arguments = ["provides"] + infoPaths
        process.standardOutput = outputPipe
        process.standardError = errorPipe
        try process.run()
        process.waitUntilExit()

        let output = String(data: outputPipe.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8) ?? ""
        let error = String(data: errorPipe.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8) ?? ""
        guard process.terminationStatus == 0 else {
            throw NSError(
                domain: "ApplicationCatalog",
                code: Int(process.terminationStatus),
                userInfo: [NSLocalizedDescriptionKey: error.isEmpty ? "MacPorts ownership lookup failed" : error]
            )
        }

        return output
    }
}
