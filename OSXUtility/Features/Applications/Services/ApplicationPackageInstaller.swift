import Foundation

/// Downloads the latest macOS release asset for a Repo Store result and installs its payload.
final class ApplicationPackageInstaller: @unchecked Sendable {
    private static let maximumPackageSize: Int64 = ApplicationUpdateInstaller.maximumArchiveSize
    private static let githubAPIBaseURL = URL(string: "https://api.github.com")!

    func downloadAndInstall(
        repository: String,
        privilegedCommand: @escaping @Sendable (String) async throws -> String,
        progress: @escaping @Sendable (Int) -> Void,
        log: @escaping @Sendable (String) -> Void
    ) async throws -> String? {
        let repositoryParts = try Self.repositoryParts(repository)
        let workspace = try await Task.detached(priority: .utility) {
            try Self.createWorkspace()
        }.value
        var sourceAssetName = "安装包"
        var downloadedPackageURL: URL?
        var installationWarnings: [String] = []

        do {
            log("Repo Store 安装：查询 \(repository) 的最新 GitHub Release")
            let release = try await Self.fetchLatestRelease(owner: repositoryParts.owner, name: repositoryParts.name)
            let asset = try Self.selectMacOSAsset(from: release.assets)
            sourceAssetName = asset.name
            guard asset.size > 0, asset.size <= Self.maximumPackageSize else {
                throw ApplicationPackageInstallError.invalidPackageSize
            }
            guard let downloadURL = URL(string: asset.browserDownloadURL),
                  downloadURL.scheme?.lowercased() == "https",
                  downloadURL.host?.lowercased() == "github.com" else {
                throw ApplicationPackageInstallError.invalidDownloadURL
            }

            log("Repo Store 安装：Release \(release.tagName ?? "latest")，选择 \(asset.name)（\(Self.byteDescription(asset.size))），下载地址 \(downloadURL.absoluteString)")
            let packageURL = try await ApplicationUpdateDownloadSession(
                directory: workspace,
                fileExtension: asset.format.downloadSuffix,
                expectedLength: asset.size,
                progress: progress
            ).download(from: downloadURL)
            downloadedPackageURL = packageURL
            log("Repo Store 安装：下载完成，开始识别安装包格式 \(asset.format.displayName)")

            installationWarnings = try await Self.install(
                packageURL,
                format: asset.format,
                workspace: workspace,
                privilegedCommand: privilegedCommand,
                log: log,
                nestingDepth: 0
            )
            log("Repo Store 安装：\(repository) 安装完成")
            for warning in installationWarnings {
                log("Repo Store 安装警告：\(warning)")
            }
        } catch {
            log("Repo Store 安装：\(repository) 失败：\(error.localizedDescription)")
            do {
                try await Self.removeWorkspace(workspace)
                log("Repo Store 安装：已清理下载文件和临时目录")
            } catch {
                log("Repo Store 安装：临时文件清理失败：\(error.localizedDescription)")
            }
            throw error
        }

        do {
            try await Self.removeWorkspace(workspace)
            log("Repo Store 安装：已移除安装包源文件 \(sourceAssetName) 和临时解压目录")
        } catch {
            let reason = error.localizedDescription
            if await Self.removeDownloadedPackage(downloadedPackageURL, within: workspace) {
                log("Repo Store 安装：安装包源文件已单独移除；临时目录清理失败：\(reason)")
                installationWarnings.append("安装包源文件已移除，但临时目录清理失败：\(reason)")
            } else {
                log("Repo Store 安装：应用已安装，但安装包源文件清理失败：\(reason)")
                installationWarnings.append("安装包源文件清理失败：\(reason)")
            }
        }
        return installationWarnings.isEmpty ? nil : installationWarnings.joined(separator: "\n")
    }

    private static func repositoryParts(_ repository: String) throws -> (owner: String, name: String) {
        let parts = repository.split(separator: "/", omittingEmptySubsequences: false)
        let allowed = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_.-")
        guard parts.count == 2,
              parts.allSatisfy({ $0 != "." && $0 != ".." && !$0.isEmpty && $0.unicodeScalars.allSatisfy(allowed.contains) }) else {
            throw ApplicationPackageInstallError.invalidRepository
        }
        return (String(parts[0]), String(parts[1]))
    }

    private static func createWorkspace() throws -> URL {
        let workspace = FileManager.default.temporaryDirectory
            .appendingPathComponent("OSXUtility-RepoStore", isDirectory: true)
            .appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(
            at: workspace,
            withIntermediateDirectories: true,
            attributes: [.posixPermissions: 0o700]
        )
        return workspace
    }

    private static func fetchLatestRelease(owner: String, name: String) async throws -> GitHubRelease {
        let url = githubAPIBaseURL
            .appendingPathComponent("repos")
            .appendingPathComponent(owner)
            .appendingPathComponent(name)
            .appendingPathComponent("releases")
            .appendingPathComponent("latest")
        var request = URLRequest(url: url)
        request.timeoutInterval = 30
        request.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")
        request.setValue("OSXUtility", forHTTPHeaderField: "User-Agent")

        let (data, response) = try await URLSession.shared.data(for: request)
        guard let httpResponse = response as? HTTPURLResponse,
              (200..<300).contains(httpResponse.statusCode) else {
            throw ApplicationPackageInstallError.releaseLookupFailed(statusCode: (response as? HTTPURLResponse)?.statusCode)
        }
        guard data.count <= 10 * 1024 * 1024 else {
            throw ApplicationPackageInstallError.releaseMetadataTooLarge
        }
        return try JSONDecoder().decode(GitHubRelease.self, from: data)
    }

    private static func selectMacOSAsset(from assets: [GitHubReleaseAsset]) throws -> SelectedPackageAsset {
        let architecture = currentArchitecture
        let candidates = assets.compactMap { asset -> (asset: GitHubReleaseAsset, format: PackageFormat, score: Int)? in
            guard asset.state == "uploaded",
                  asset.size > 0,
                  asset.size <= maximumPackageSize,
                  let format = PackageFormat(filename: asset.name),
                  let url = URL(string: asset.browserDownloadURL),
                  url.scheme?.lowercased() == "https",
                  url.host?.lowercased() == "github.com" else { return nil }

            let name = asset.name.lowercased()
            let assetNameTokens = Set(name.split(whereSeparator: { !$0.isLetter && !$0.isNumber }).map(String.init))
            let excludedTerms = ["windows", "win32", "win64", "linux", "freebsd", "source", "sources", "checksum", "sha256", "sha512", "asc", "sig"]
            guard !excludedTerms.contains(where: assetNameTokens.contains) else { return nil }

            let platformTerms = ["macos", "mac-os", "mac_os", "darwin", "osx", "mac"]
            let hasPlatformMarker = platformTerms.contains(where: name.contains)
            let armTerms = ["arm64", "aarch64", "apple-silicon", "apple_silicon"]
            let intelTerms = ["x86_64", "x64", "intel", "amd64"]
            let hasArmMarker = armTerms.contains(where: name.contains)
            let hasIntelMarker = intelTerms.contains(where: name.contains)
            if architecture == .arm64, hasIntelMarker, !hasArmMarker, !name.contains("universal") { return nil }
            if architecture == .x86_64, hasArmMarker, !hasIntelMarker, !name.contains("universal") { return nil }

            var score = hasPlatformMarker ? 4 : 0
            if name.contains("universal") {
                score += 3
            } else if architecture == .arm64, hasArmMarker {
                score += 5
            } else if architecture == .x86_64, hasIntelMarker {
                score += 5
            }
            if format == .packageInstaller { score += 1 }
            return (asset, format, score)
        }

        guard let selected = candidates.max(by: { lhs, rhs in
            if lhs.score == rhs.score { return lhs.asset.name.localizedStandardCompare(rhs.asset.name) == .orderedDescending }
            return lhs.score < rhs.score
        }) else {
            throw ApplicationPackageInstallError.noMacOSInstallAsset
        }
        return SelectedPackageAsset(
            name: selected.asset.name,
            browserDownloadURL: selected.asset.browserDownloadURL,
            size: selected.asset.size,
            format: selected.format
        )
    }

    private static var currentArchitecture: Architecture {
        #if arch(arm64)
        return .arm64
        #else
        return .x86_64
        #endif
    }

    private static func install(
        _ packageURL: URL,
        format: PackageFormat,
        workspace: URL,
        privilegedCommand: @escaping @Sendable (String) async throws -> String,
        log: @escaping @Sendable (String) -> Void,
        nestingDepth: Int
    ) async throws -> [String] {
        guard nestingDepth <= 2 else { throw ApplicationPackageInstallError.nestedPackageTooDeep }
        switch format {
        case .applicationArchive:
            let extractionDirectory = workspace.appendingPathComponent("extracted-\(UUID().uuidString)", isDirectory: true)
            try await Task.detached(priority: .utility) {
                try FileManager.default.createDirectory(at: extractionDirectory, withIntermediateDirectories: true)
                switch format.archiveKind {
                case .zip:
                    _ = try runProcess("/usr/bin/ditto", arguments: ["-x", "-k", packageURL.path, extractionDirectory.path])
                case .tar:
                    _ = try runProcess("/usr/bin/tar", arguments: ["-xf", packageURL.path, "-C", extractionDirectory.path])
                case nil:
                    throw ApplicationPackageInstallError.unsupportedPackageFormat
                }
            }.value
            log("Repo Store 安装：压缩包解压完成")
            let payload = try await Task.detached(priority: .utility) {
                try findInstallablePayload(in: extractionDirectory)
            }.value
            return try await install(
                payload.url,
                format: payload.format,
                workspace: workspace,
                privilegedCommand: privilegedCommand,
                log: log,
                nestingDepth: nestingDepth + 1
            )
        case .diskImage:
            return try await installDiskImage(
                packageURL,
                workspace: workspace,
                privilegedCommand: privilegedCommand,
                log: log,
                nestingDepth: nestingDepth
            )
        case .packageInstaller:
            log("Repo Store 安装：开始运行 macOS PKG 安装程序")
            let output = try await privilegedCommand("/usr/sbin/installer -pkg \(shellQuote(packageURL.path)) -target /")
            if !output.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                log("Repo Store 安装：PKG 安装程序输出：\(output.trimmingCharacters(in: .whitespacesAndNewlines))")
            }
            return []
        case .applicationBundle:
            try await installApplicationBundle(at: packageURL, privilegedCommand: privilegedCommand, log: log)
            return []
        case .unsupported:
            throw ApplicationPackageInstallError.unsupportedPackageFormat
        }
    }

    private static func installDiskImage(
        _ diskImageURL: URL,
        workspace: URL,
        privilegedCommand: @escaping @Sendable (String) async throws -> String,
        log: @escaping @Sendable (String) -> Void,
        nestingDepth: Int
    ) async throws -> [String] {
        let mountPoint = workspace.appendingPathComponent("mounted-\(UUID().uuidString)", isDirectory: true)
        try await Task.detached(priority: .utility) {
            try FileManager.default.createDirectory(at: mountPoint, withIntermediateDirectories: true)
            _ = try runProcess("/usr/bin/hdiutil", arguments: [
                "attach", diskImageURL.path, "-nobrowse", "-readonly", "-mountpoint", mountPoint.path
            ])
        }.value
        log("Repo Store 安装：DMG 已只读挂载，正在检查 .app 和 .pkg")

        let payload: InstallablePayload
        do {
            payload = try await Task.detached(priority: .utility) {
                try findInstallablePayload(in: mountPoint)
            }.value
        } catch {
            await logDetachResult(at: mountPoint, log: log, context: "查找安装内容失败后")
            throw error
        }

        var installationWarnings: [String]
        do {
            installationWarnings = try await install(
                payload.url,
                format: payload.format,
                workspace: workspace,
                privilegedCommand: privilegedCommand,
                log: log,
                nestingDepth: nestingDepth + 1
            )
        } catch {
            await logDetachResult(at: mountPoint, log: log, context: "安装失败后")
            throw error
        }
        do {
            try await detachDiskImage(at: mountPoint)
            log("Repo Store 安装：DMG 已卸载")
        } catch {
            log("Repo Store 安装：DMG 卸载失败：\(error.localizedDescription)")
            installationWarnings.append("安装内容已部署，但 DMG 未能卸载：\(error.localizedDescription)")
        }
        return installationWarnings
    }

    private static func logDetachResult(
        at mountPoint: URL,
        log: @escaping @Sendable (String) -> Void,
        context: String
    ) async {
        do {
            try await detachDiskImage(at: mountPoint)
            log("Repo Store 安装：DMG 已卸载（\(context)）")
        } catch {
            log("Repo Store 安装：DMG 卸载失败（\(context)）：\(error.localizedDescription)")
        }
    }

    private static func detachDiskImage(at mountPoint: URL) async throws {
        try await Task.detached(priority: .utility) {
            _ = try runProcess("/usr/bin/hdiutil", arguments: ["detach", mountPoint.path, "-quiet"])
            try? FileManager.default.removeItem(at: mountPoint)
        }.value
    }

    private static func findInstallablePayload(in directory: URL) throws -> InstallablePayload {
        var applications: [URL] = []
        var packages: [InstallablePayload] = []
        guard let enumerator = FileManager.default.enumerator(
            at: directory,
            includingPropertiesForKeys: [.isSymbolicLinkKey],
            options: [.skipsHiddenFiles]
        ) else {
            throw ApplicationPackageInstallError.installablePayloadNotFound
        }
        let rootPath = directory.standardizedFileURL.path + "/"

        while let url = enumerator.nextObject() as? URL {
            let normalizedPath = url.standardizedFileURL.path
            guard normalizedPath.hasPrefix(rootPath),
                  (try? url.resourceValues(forKeys: [.isSymbolicLinkKey]).isSymbolicLink) != true else { continue }

            let suffix = url.pathExtension.lowercased()
            if suffix == "app" {
                applications.append(url)
                enumerator.skipDescendants()
            } else if suffix == "pkg" || suffix == "mpkg" {
                packages.append(InstallablePayload(url: url, format: .packageInstaller))
                enumerator.skipDescendants()
            } else if suffix == "dmg" {
                packages.append(InstallablePayload(url: url, format: .diskImage))
            }
        }

        if applications.count == 1 {
            return InstallablePayload(url: applications[0], format: .applicationBundle)
        }
        if applications.count > 1 {
            throw ApplicationPackageInstallError.multipleApplicationsFound
        }
        guard packages.count == 1, let package = packages.first else {
            throw packages.isEmpty
                ? ApplicationPackageInstallError.installablePayloadNotFound
                : ApplicationPackageInstallError.multipleInstallersFound
        }
        return package
    }

    private static func installApplicationBundle(
        at sourceURL: URL,
        privilegedCommand: @escaping @Sendable (String) async throws -> String,
        log: @escaping @Sendable (String) -> Void
    ) async throws {
        let bundle = await Task.detached(priority: .utility) {
            Bundle(url: sourceURL)
        }.value
        guard bundle?.bundleIdentifier != nil else {
            throw ApplicationPackageInstallError.invalidApplicationBundle
        }
        let applicationName = sourceURL.lastPathComponent
        guard applicationName.lowercased().hasSuffix(".app"),
              applicationName != ".app",
              !applicationName.contains("/") else {
            throw ApplicationPackageInstallError.invalidApplicationBundle
        }

        let destinationURL = URL(fileURLWithPath: "/Applications", isDirectory: true)
            .appendingPathComponent(applicationName, isDirectory: true)
        let stagingURL = destinationURL.deletingLastPathComponent()
            .appendingPathComponent(".\(applicationName).installing-\(UUID().uuidString)", isDirectory: true)
        let command = "/usr/bin/test ! -e \(shellQuote(destinationURL.path)) " +
            "|| { echo '目标应用已存在，未覆盖现有应用'; exit 73; }; " +
            "/usr/bin/ditto \(shellQuote(sourceURL.path)) \(shellQuote(stagingURL.path)) " +
            "|| { /bin/rm -rf \(shellQuote(stagingURL.path)); exit 1; }; " +
            "/bin/mv \(shellQuote(stagingURL.path)) \(shellQuote(destinationURL.path)) " +
            "|| { /bin/rm -rf \(shellQuote(stagingURL.path)); exit 1; }"
        log("Repo Store 安装：正在将 \(applicationName) 安装到 /Applications")
        _ = try await privilegedCommand(command)
        log("Repo Store 安装：应用已安装到 \(destinationURL.path)")
    }

    private static func runProcess(_ executable: String, arguments: [String]) throws -> String {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: executable)
        process.arguments = arguments
        process.standardInput = FileHandle.nullDevice
        let outputPipe = Pipe()
        process.standardOutput = outputPipe
        process.standardError = outputPipe
        try process.run()
        let output = outputPipe.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        let text = String(data: output, encoding: .utf8) ?? ""
        guard process.terminationStatus == 0 else {
            throw ApplicationPackageInstallError.commandFailed(
                command: URL(fileURLWithPath: executable).lastPathComponent,
                output: text.trimmingCharacters(in: .whitespacesAndNewlines)
            )
        }
        return text
    }

    private static func shellQuote(_ value: String) -> String {
        "'" + value.replacingOccurrences(of: "'", with: "'\\''") + "'"
    }

    private static func byteDescription(_ bytes: Int64) -> String {
        ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file)
    }

    private static func removeWorkspace(_ workspace: URL) async throws {
        try await Task.detached(priority: .utility) {
            try FileManager.default.removeItem(at: workspace)
        }.value
    }

    private static func removeDownloadedPackage(_ packageURL: URL?, within workspace: URL) async -> Bool {
        guard let packageURL else { return false }
        let packagePath = packageURL.standardizedFileURL.path
        let workspacePath = workspace.standardizedFileURL.path
        guard packagePath.hasPrefix(workspacePath.hasSuffix("/") ? workspacePath : workspacePath + "/") else {
            return false
        }
        return await Task.detached(priority: .utility) {
            if FileManager.default.fileExists(atPath: packagePath) {
                do {
                    try FileManager.default.removeItem(atPath: packagePath)
                } catch {
                    return false
                }
            }
            return !FileManager.default.fileExists(atPath: packagePath)
        }.value
    }
}

private enum Architecture: Equatable, Sendable {
    case arm64
    case x86_64
}

private enum ArchiveKind: Equatable, Sendable {
    case zip
    case tar
}

private enum PackageFormat: Equatable, Sendable {
    case applicationArchive(ArchiveKind)
    case diskImage
    case packageInstaller
    case applicationBundle
    case unsupported

    init?(filename: String) {
        let lowercased = filename.lowercased()
        if lowercased.hasSuffix(".tar.gz") || lowercased.hasSuffix(".tgz") ||
            lowercased.hasSuffix(".tar.xz") || lowercased.hasSuffix(".txz") ||
            lowercased.hasSuffix(".tar.bz2") || lowercased.hasSuffix(".tbz2") || lowercased.hasSuffix(".tbz") ||
            lowercased.hasSuffix(".tar.lzma") || lowercased.hasSuffix(".tlz") ||
            lowercased.hasSuffix(".tar.z") || lowercased.hasSuffix(".taz") ||
            lowercased.hasSuffix(".tar") {
            self = .applicationArchive(.tar)
        } else if lowercased.hasSuffix(".zip") {
            self = .applicationArchive(.zip)
        } else if lowercased.hasSuffix(".dmg") {
            self = .diskImage
        } else if lowercased.hasSuffix(".pkg") || lowercased.hasSuffix(".mpkg") {
            self = .packageInstaller
        } else {
            return nil
        }
    }

    var downloadSuffix: String {
        switch self {
        case .applicationArchive(.zip): "zip"
        case .applicationArchive(.tar): "archive"
        case .diskImage: "dmg"
        case .packageInstaller: "pkg"
        case .applicationBundle, .unsupported: "archive"
        }
    }

    var archiveKind: ArchiveKind? {
        guard case .applicationArchive(let kind) = self else { return nil }
        return kind
    }

    var displayName: String {
        switch self {
        case .applicationArchive(.zip): "ZIP 压缩包"
        case .applicationArchive(.tar): "TAR 压缩包"
        case .diskImage: "DMG 磁盘映像"
        case .packageInstaller: "PKG 安装包"
        case .applicationBundle: ".app 应用"
        case .unsupported: "未知格式"
        }
    }
}

private struct GitHubRelease: Decodable {
    let tagName: String?
    let assets: [GitHubReleaseAsset]

    enum CodingKeys: String, CodingKey {
        case tagName = "tag_name"
        case assets
    }
}

private struct GitHubReleaseAsset: Decodable {
    let name: String
    let browserDownloadURL: String
    let size: Int64
    let state: String

    enum CodingKeys: String, CodingKey {
        case name
        case browserDownloadURL = "browser_download_url"
        case size
        case state
    }
}

private struct SelectedPackageAsset {
    let name: String
    let browserDownloadURL: String
    let size: Int64
    let format: PackageFormat
}

private struct InstallablePayload {
    let url: URL
    let format: PackageFormat
}

private enum ApplicationPackageInstallError: LocalizedError {
    case invalidRepository
    case releaseLookupFailed(statusCode: Int?)
    case releaseMetadataTooLarge
    case noMacOSInstallAsset
    case invalidDownloadURL
    case invalidPackageSize
    case unsupportedPackageFormat
    case nestedPackageTooDeep
    case installablePayloadNotFound
    case multipleApplicationsFound
    case multipleInstallersFound
    case invalidApplicationBundle
    case commandFailed(command: String, output: String)

    var errorDescription: String? {
        switch self {
        case .invalidRepository: return "Repo Store 仓库标识无效。"
        case .releaseLookupFailed(let statusCode):
            return statusCode.map { "无法读取该仓库最新的 GitHub Release（HTTP \($0)）。" }
                ?? "无法读取该仓库最新的 GitHub Release。"
        case .releaseMetadataTooLarge: return "GitHub Release 元数据大小异常。"
        case .noMacOSInstallAsset: return "最新 GitHub Release 中没有可识别的 macOS 安装包。"
        case .invalidDownloadURL: return "安装包下载地址不是可信的 GitHub HTTPS 地址。"
        case .invalidPackageSize: return "安装包大小无效或超过 1.5 GB。"
        case .unsupportedPackageFormat: return "不支持此安装包格式；当前支持 ZIP、常见 TAR 压缩变体、DMG、PKG 和 MPKG。"
        case .nestedPackageTooDeep: return "安装包嵌套层数过多，已停止处理。"
        case .installablePayloadNotFound: return "压缩包或磁盘映像中没有找到 .app、.dmg、.pkg 或 .mpkg 安装内容。"
        case .multipleApplicationsFound: return "安装包中包含多个 .app，无法安全判断要安装哪一个。"
        case .multipleInstallersFound: return "安装包中包含多个 DMG 或 PKG/MPKG，无法安全判断要运行哪一个。"
        case .invalidApplicationBundle: return "安装包中的 .app 无法识别或 Bundle ID 缺失。"
        case .commandFailed(let command, let output): return "\(command) 执行失败：\(output)"
        }
    }
}
