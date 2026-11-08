import Foundation

/// Discovers app bundles and asks the local MacPorts registry which ones it owns.
/// Its configuration is immutable, so calls may safely run on a background queue.
final class ApplicationCatalog: @unchecked Sendable {
    private let applicationRoots: [URL]
    private let portCommand: String

    init(
        applicationsURL: URL = URL(fileURLWithPath: "/Applications", isDirectory: true),
        userApplicationsURL: URL? = nil,
        portCommand: String = "/opt/local/bin/port"
    ) {
        var roots = [applicationsURL]
        if let userApplicationsURL {
            roots.append(userApplicationsURL)
        } else if applicationsURL.standardizedFileURL.path == "/Applications" {
            roots.append(FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Applications", isDirectory: true))
        }
        var uniqueRoots: [URL] = []
        var seenRoots = Set<String>()
        for root in roots where seenRoots.insert(root.standardizedFileURL.path).inserted {
            uniqueRoots.append(root)
        }
        self.applicationRoots = uniqueRoots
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
        var applicationURLs: [URL] = []
        var scannedRootCount = 0
        for root in applicationRoots where fileManager.fileExists(atPath: root.path) {
            guard let enumerator = fileManager.enumerator(
                at: root,
                includingPropertiesForKeys: [.isPackageKey, .isSymbolicLinkKey],
                options: [.skipsHiddenFiles, .skipsPackageDescendants]
            ) else {
                continue
            }
            scannedRootCount += 1
            for case let url as URL in enumerator where url.pathExtension.lowercased() == "app" {
                let values = try? url.resourceValues(forKeys: [.isSymbolicLinkKey])
                guard values?.isSymbolicLink != true else { continue }
                applicationURLs.append(url)
                enumerator.skipDescendants()
            }
        }
        guard scannedRootCount > 0 else {
            throw CocoaError(.fileReadUnknown)
        }

        var seenPaths = Set<String>()
        applicationURLs = applicationURLs.filter { seenPaths.insert($0.standardizedFileURL.path).inserted }

        let ownershipPaths = applicationURLs.compactMap { url -> String? in
            let infoURL = url.resolvingSymlinksInPath()
                .appendingPathComponent("Contents/Info.plist")
            return fileManager.fileExists(atPath: infoURL.path) ? infoURL.path : nil
        }
        let owners = (try? resolveOwners(for: Array(Set(ownershipPaths)).sorted())) ?? [:]

        return applicationURLs.map { url in
            let bundle = Bundle(url: url)
            let name = (bundle?.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String)
                ?? (bundle?.object(forInfoDictionaryKey: "CFBundleName") as? String)
                ?? url.deletingPathExtension().lastPathComponent
            let version = (bundle?.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String)
                ?? (bundle?.object(forInfoDictionaryKey: "CFBundleVersion") as? String)
            let infoPath = url.resolvingSymlinksInPath()
                .appendingPathComponent("Contents/Info.plist").path
            let bundleIdentifier = (bundle?.object(forInfoDictionaryKey: "CFBundleIdentifier") as? String)
                .flatMap { $0.isEmpty ? nil : $0 }
            let buildVersion = (bundle?.object(forInfoDictionaryKey: "CFBundleVersion") as? String)
                .flatMap { $0.isEmpty ? nil : $0 }
            let feedURL = (bundle?.object(forInfoDictionaryKey: "SUFeedURL") as? String)
                .flatMap(URL.init(string:))
            let hasAppStoreReceipt = fileManager.fileExists(
                atPath: url.appendingPathComponent("Contents/_MASReceipt/receipt").path
            )

            return InstalledApplication(
                path: url.path,
                name: name,
                bundleVersion: version,
                portName: owners[infoPath],
                bundleIdentifier: bundleIdentifier,
                buildVersion: buildVersion,
                sparkleFeedURL: feedURL,
                hasAppStoreReceipt: hasAppStoreReceipt
            )
        }
        .sorted {
            let nameOrder = $0.name.localizedStandardCompare($1.name)
            return nameOrder == .orderedSame
                ? $0.path.localizedStandardCompare($1.path) == .orderedAscending
                : nameOrder == .orderedAscending
        }
    }

    private func resolveOwners(for infoPaths: [String]) throws -> [String: String] {
        var owners: [String: String] = [:]
        guard FileManager.default.isExecutableFile(atPath: portCommand) else { return owners }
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
