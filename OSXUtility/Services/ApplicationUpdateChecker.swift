import Foundation

final class ApplicationUpdateChecker: @unchecked Sendable {
    private let session: URLSession

    init(session: URLSession = .shared) {
        self.session = session
    }

    func check(
        applications: [InstalledApplication],
        forceRefreshCatalog: Bool = false
    ) async -> [String: [ApplicationUpdateResult]] {
        let casks = applications.isEmpty
            ? []
            : ((try? await HomebrewCaskCatalog.load(forceRefresh: forceRefreshCatalog)) ?? [])

        typealias Candidate = (application: InstalledApplication, source: ApplicationUpdateSource, cask: HomebrewCaskRelease?)
        let candidates: [Candidate] = applications.flatMap { application in
            let cask = HomebrewCaskCatalog.match(for: application, in: casks)
            var applicationCandidates: [Candidate] = []
            if application.hasAppStoreReceipt {
                applicationCandidates.append((application, .appStore, nil))
            }
            if application.sparkleFeedURL != nil {
                applicationCandidates.append((application, .sparkle, nil))
            }
            if let cask {
                applicationCandidates.append((application, .homebrew, cask))
            }
            return applicationCandidates
        }

        let sourceResults = await withTaskGroup(of: (String, ApplicationUpdateResult?).self) { group in
            let maximumConcurrentChecks = 6
            var results: [String: [ApplicationUpdateResult]] = [:]
            var nextCandidateIndex = min(maximumConcurrentChecks, candidates.count)
            for candidate in candidates.prefix(maximumConcurrentChecks) {
                group.addTask {
                    (
                        candidate.application.id,
                        await self.check(candidate.application, source: candidate.source, cask: candidate.cask)
                    )
                }
            }

            while let (path, result) = await group.next() {
                if let result {
                    results[path, default: []].append(result)
                }
                if nextCandidateIndex < candidates.count {
                    let candidate = candidates[nextCandidateIndex]
                    group.addTask {
                        (
                            candidate.application.id,
                            await self.check(candidate.application, source: candidate.source, cask: candidate.cask)
                        )
                    }
                    nextCandidateIndex += 1
                }
            }
            return results
        }

        return sourceResults.mapValues { $0.sorted { $0.source.title < $1.source.title } }
    }

    private func check(
        _ application: InstalledApplication,
        source: ApplicationUpdateSource,
        cask: HomebrewCaskRelease?
    ) async -> ApplicationUpdateResult? {
        switch source {
        case .macPorts:
            return nil
        case .homebrew:
            guard let cask else { return nil }
            return checkHomebrew(application, cask: cask)
        case .sparkle:
            guard let feedURL = application.sparkleFeedURL else { return nil }
            return await checkSparkle(application, feedURL: feedURL)
        case .appStore:
            guard application.hasAppStoreReceipt else { return nil }
            return await checkAppStore(application)
        }
    }

    private func checkSparkle(_ application: InstalledApplication, feedURL: URL) async -> ApplicationUpdateResult? {
        guard feedURL.scheme?.lowercased() == "https", feedURL.host != nil else {
            return result(
                source: .sparkle,
                status: .failed,
                installedVersion: application.buildVersion ?? application.bundleVersion,
                message: "Sparkle 更新源不是 HTTPS 地址，已跳过。"
            )
        }
        var request = URLRequest(url: feedURL)
        request.timeoutInterval = 25
        request.setValue("application/rss+xml, application/xml, text/xml", forHTTPHeaderField: "Accept")

        do {
            let (data, response) = try await session.data(for: request)
            guard let response = response as? HTTPURLResponse,
                  (200..<300).contains(response.statusCode),
                  data.count <= 5 * 1024 * 1024 else {
                return result(
                    source: .sparkle,
                    status: .failed,
                    installedVersion: application.buildVersion ?? application.bundleVersion,
                    message: "Sparkle 更新源返回了无效响应。"
                )
            }

            let items = try SparkleAppcastParser.parse(data)
            guard let installedVersion = application.buildVersion ?? application.bundleVersion else {
                return result(
                    source: .sparkle,
                    status: .failed,
                    installedVersion: nil,
                    message: "应用没有可比较的版本号。"
                )
            }

            let compatibleItems = items.filter { item in
                guard let minimum = item.minimumSystemVersion else { return true }
                guard let comparison = compareVersions(currentSystemVersion, minimum) else { return false }
                return comparison != .orderedAscending
            }
            let latest = compatibleItems
                .filter { $0.version != nil }
                .max {
                    guard let left = $0.version, let right = $1.version,
                          let comparison = compareVersions(left, right) else { return false }
                    return comparison == .orderedAscending
                }
            guard let latest, let version = latest.version else {
                return result(
                    source: .sparkle,
                    status: .current,
                    installedVersion: installedVersion,
                    message: "更新源没有返回适用于此 macOS 版本的更新。"
                )
            }

            guard let versionComparison = compareVersions(version, installedVersion) else {
                return result(
                    source: .sparkle,
                    status: .failed,
                    installedVersion: installedVersion,
                    latestVersion: latest.shortVersion ?? version,
                    message: "更新源提供的版本格式无法安全比较。"
                )
            }
            guard versionComparison == .orderedDescending else {
                return result(
                    source: .sparkle,
                    status: .current,
                    installedVersion: installedVersion,
                    latestVersion: latest.shortVersion ?? version,
                    updateURL: latest.webPageURL,
                    message: "未发现更高版本。"
                )
            }

            let updateURL = latest.webPageURL ?? latest.releaseNotesURL ?? latest.downloadURL
            return result(
                source: .sparkle,
                status: .available,
                installedVersion: installedVersion,
                latestVersion: latest.shortVersion ?? version,
                updateURL: updateURL,
                downloadURL: latest.downloadURL,
                archiveSignature: latest.edSignature,
                archiveLength: latest.downloadLength,
                message: latest.downloadURL == nil
                    ? "发现 Sparkle 新版本，但更新源没有提供 HTTPS 安装包。"
                    : latest.edSignature == nil
                        ? "发现 Sparkle 新版本，但更新包没有 EdDSA 签名，无法安全自动安装。"
                        : "发现已签名的 Sparkle 更新，将在后台下载并安装。"
            )
        } catch {
            return result(
                source: .sparkle,
                status: .failed,
                installedVersion: application.buildVersion ?? application.bundleVersion,
                message: "Sparkle 更新源查询失败：\(error.localizedDescription)"
            )
        }
    }

    private func checkAppStore(_ application: InstalledApplication) async -> ApplicationUpdateResult? {
        guard let bundleIdentifier = application.bundleIdentifier,
              let installedVersion = application.bundleVersion,
              var components = URLComponents(string: "https://itunes.apple.com/lookup") else {
            return result(
                source: .appStore,
                status: .failed,
                installedVersion: application.bundleVersion,
                message: "缺少 Bundle ID 或应用版本，无法查询 App Store。"
            )
        }
        components.queryItems = [
            URLQueryItem(name: "bundleId", value: bundleIdentifier),
            URLQueryItem(name: "country", value: appStoreCountryCode)
        ]
        guard let url = components.url else { return nil }

        var request = URLRequest(url: url)
        request.timeoutInterval = 20
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        do {
            let (data, response) = try await session.data(for: request)
            guard let response = response as? HTTPURLResponse,
                  (200..<300).contains(response.statusCode),
                  let payload = try JSONSerialization.jsonObject(with: data) as? [String: Any],
                  let records = payload["results"] as? [[String: Any]],
                  let record = records.first(where: {
                      ($0["bundleId"] as? String)?.caseInsensitiveCompare(bundleIdentifier) == .orderedSame
                  }),
                  let latestVersion = record["version"] as? String else {
                return result(
                    source: .appStore,
                    status: .failed,
                    installedVersion: installedVersion,
                    message: "App Store 没有返回匹配的应用记录。"
                )
            }

            let storeURL = (record["trackViewUrl"] as? String).flatMap(secureURL)
            guard let comparison = compareVersions(latestVersion, installedVersion) else {
                return result(
                    source: .appStore,
                    status: .failed,
                    installedVersion: installedVersion,
                    latestVersion: latestVersion,
                    updateURL: storeURL,
                    message: "App Store 返回的版本格式无法安全比较。"
                )
            }
            let newer = comparison == .orderedDescending
            return result(
                source: .appStore,
                status: newer ? .available : .current,
                installedVersion: installedVersion,
                latestVersion: latestVersion,
                updateURL: storeURL,
                message: newer ? "发现 App Store 新版本。" : "App Store 未发现更高版本。"
            )
        } catch {
            return result(
                source: .appStore,
                status: .failed,
                installedVersion: installedVersion,
                message: "App Store 查询失败：\(error.localizedDescription)"
            )
        }
    }

    private func checkHomebrew(_ application: InstalledApplication, cask: HomebrewCaskRelease) -> ApplicationUpdateResult? {
        guard let installedVersion = application.bundleVersion else {
            return result(
                source: .homebrew,
                status: .failed,
                installedVersion: nil,
                caskToken: cask.token,
                message: "应用没有可比较的版本号。"
            )
        }

        guard let comparison = compareVersions(cask.version, installedVersion) else {
            return result(
                source: .homebrew,
                status: .failed,
                installedVersion: installedVersion,
                latestVersion: cask.version,
                updateURL: cask.homepage,
                caskToken: cask.token,
                message: "Homebrew Cask 的版本格式无法安全比较。"
            )
        }
        let newer = comparison == .orderedDescending
        return result(
            source: .homebrew,
            status: newer ? .available : .current,
            installedVersion: installedVersion,
            latestVersion: cask.version,
            updateURL: cask.homepage,
            caskToken: cask.token,
            message: newer ? "发现 Homebrew Cask 新版本。" : "Homebrew Cask 未发现更高版本。"
        )
    }

    private func result(
        source: ApplicationUpdateSource,
        status: ApplicationUpdateStatus,
        installedVersion: String?,
        latestVersion: String? = nil,
        updateURL: URL? = nil,
        downloadURL: URL? = nil,
        archiveSignature: String? = nil,
        archiveLength: Int64? = nil,
        caskToken: String? = nil,
        message: String
    ) -> ApplicationUpdateResult {
        ApplicationUpdateResult(
            source: source,
            status: status,
            installedVersion: installedVersion,
            latestVersion: latestVersion,
            updateURL: updateURL,
            downloadURL: downloadURL,
            archiveSignature: archiveSignature,
            archiveLength: archiveLength,
            caskToken: caskToken,
            message: message
        )
    }

    private var currentSystemVersion: String {
        let version = ProcessInfo.processInfo.operatingSystemVersion
        return "\(version.majorVersion).\(version.minorVersion).\(version.patchVersion)"
    }

    private var appStoreCountryCode: String {
        let candidate = UserDefaults.standard.string(forKey: "applicationUpdateStoreRegion") ?? "us"
        let validCountryCode = candidate.count == 2 && candidate.unicodeScalars.allSatisfy {
            CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyz").contains($0)
        }
        return validCountryCode ? candidate : "us"
    }

    private func compareVersions(_ lhs: String, _ rhs: String) -> ComparisonResult? {
        let digitSet = CharacterSet.decimalDigits
        guard lhs.unicodeScalars.contains(where: digitSet.contains),
              rhs.unicodeScalars.contains(where: digitSet.contains) else {
            return nil
        }
        return lhs.compare(rhs, options: [.numeric, .caseInsensitive])
    }

    private func secureURL(_ value: String?) -> URL? {
        guard let value, let url = URL(string: value), url.scheme?.lowercased() == "https", url.host != nil else {
            return nil
        }
        return url
    }
}
