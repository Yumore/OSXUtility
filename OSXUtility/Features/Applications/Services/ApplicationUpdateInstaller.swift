import AppKit
import CryptoKit
import Foundation

final class ApplicationUpdateInstaller: @unchecked Sendable {
    static let maximumArchiveSize: Int64 = 1_500_000_000
    private static let backupSuffix = ".osxutility-backup"

    func canInstall(application: InstalledApplication, update: ApplicationUpdateResult) -> Bool {
        guard update.source == .sparkle,
              let downloadURL = update.downloadURL,
              downloadURL.scheme?.lowercased() == "https",
              downloadURL.host != nil,
              ["zip", "dmg"].contains(downloadURL.pathExtension.lowercased()),
              let signature = update.archiveSignature?.trimmingCharacters(in: .whitespacesAndNewlines),
              let signatureData = Data(base64Encoded: signature),
              signatureData.count == 64,
              let installedBundle = Bundle(url: URL(fileURLWithPath: application.path, isDirectory: true)),
              let bundleIdentifier = application.bundleIdentifier,
              installedBundle.bundleIdentifier == bundleIdentifier,
              let publicKey = installedBundle.object(forInfoDictionaryKey: "SUPublicEDKey") as? String,
              let publicKeyData = Data(base64Encoded: publicKey.trimmingCharacters(in: .whitespacesAndNewlines)),
              publicKeyData.count == 32,
              (try? Curve25519.Signing.PublicKey(rawRepresentation: publicKeyData)) != nil else {
            return false
        }
        if let archiveLength = update.archiveLength,
           archiveLength <= 0 || archiveLength > Self.maximumArchiveSize {
            return false
        }
        return true
    }

    func recoverInterruptedInstalls(in roots: [URL]) async -> [String] {
        await Task.detached(priority: .utility) {
            var messages: [String] = []
            for root in roots where FileManager.default.fileExists(atPath: root.path) {
                guard let enumerator = FileManager.default.enumerator(
                    at: root,
                    includingPropertiesForKeys: [.isSymbolicLinkKey],
                    options: [.skipsPackageDescendants]
                ) else { continue }
                while let backup = enumerator.nextObject() as? URL {
                    guard backup.lastPathComponent.hasPrefix("."),
                          backup.lastPathComponent.hasSuffix(Self.backupSuffix) else {
                        if backup.pathExtension.lowercased() == "app" {
                            enumerator.skipDescendants()
                        }
                        continue
                    }
                    enumerator.skipDescendants()
                    if (try? backup.resourceValues(forKeys: [.isSymbolicLinkKey]).isSymbolicLink) == true {
                        messages.append("发现符号链接更新备份，保留原文件：\(backup.path)")
                        continue
                    }
                    let originalName = String(
                        backup.lastPathComponent
                            .dropFirst()
                            .dropLast(Self.backupSuffix.count)
                    )
                    let destination = backup.deletingLastPathComponent().appendingPathComponent(originalName, isDirectory: true)
                    do {
                        if !FileManager.default.fileExists(atPath: destination.path) {
                            try FileManager.default.moveItem(at: backup, to: destination)
                            messages.append("已恢复中断更新的应用：\(destination.path)")
                            continue
                        }
                    } catch {
                        messages.append("恢复应用备份失败 \(backup.path)：\(error.localizedDescription)")
                        continue
                    }
                    guard let bundleID = Bundle(url: backup)?.bundleIdentifier else {
                        messages.append("发现无法识别的更新备份，保留原文件：\(backup.path)")
                        continue
                    }

                    do {
                        if let destinationBundleID = Bundle(url: destination)?.bundleIdentifier,
                           destinationBundleID != bundleID {
                            messages.append("应用备份与当前位置的 Bundle ID 不一致，保留备份：\(backup.path)")
                            continue
                        }
                        if Bundle(url: destination)?.bundleIdentifier == bundleID,
                           (try? Self.runProcess("/usr/bin/codesign", arguments: ["--verify", "--deep", "--strict", destination.path])) != nil {
                            try FileManager.default.removeItem(at: backup)
                            messages.append("已清理已完成更新的旧应用备份：\(backup.path)")
                            continue
                        }
                        guard NSRunningApplication.runningApplications(withBundleIdentifier: bundleID).isEmpty else {
                            messages.append("中断更新备份待恢复，但应用正在运行：\(destination.path)")
                            continue
                        }

                        let invalidApplication = root.appendingPathComponent(".\(originalName).osxutility-recovery-\(UUID().uuidString)", isDirectory: true)
                        try FileManager.default.moveItem(at: destination, to: invalidApplication)
                        do {
                            try FileManager.default.moveItem(at: backup, to: destination)
                            try? FileManager.default.removeItem(at: invalidApplication)
                            messages.append("已从中断更新恢复原应用：\(destination.path)")
                        } catch {
                            try? FileManager.default.moveItem(at: invalidApplication, to: destination)
                            throw error
                        }
                    } catch {
                        messages.append("恢复应用备份失败 \(backup.path)：\(error.localizedDescription)")
                    }
                }
            }
            return messages
        }.value
    }

    func downloadAndInstall(
        application: InstalledApplication,
        update: ApplicationUpdateResult,
        progress: @escaping @Sendable (Int) -> Void,
        log: @escaping @Sendable (String) -> Void
    ) async throws {
        guard update.source == .sparkle,
              let downloadURL = update.downloadURL,
              let signature = update.archiveSignature else {
            throw ApplicationUpdateInstallError.missingSignedArchive
        }
        guard downloadURL.scheme?.lowercased() == "https", downloadURL.host != nil else {
            throw ApplicationUpdateInstallError.insecureDownloadURL
        }
        if let expectedLength = update.archiveLength,
           expectedLength <= 0 || expectedLength > Self.maximumArchiveSize {
            throw ApplicationUpdateInstallError.invalidArchiveSize
        }

        let workspace = try await Task.detached(priority: .utility) {
            let installedBundle = URL(fileURLWithPath: application.path, isDirectory: true)
            guard let bundleID = Bundle(url: installedBundle)?.bundleIdentifier,
                  bundleID == application.bundleIdentifier,
                  let publicKey = Bundle(url: installedBundle)?.object(forInfoDictionaryKey: "SUPublicEDKey") as? String,
                  !publicKey.isEmpty else {
                throw ApplicationUpdateInstallError.missingPublicKey
            }
            guard FileManager.default.isWritableFile(atPath: installedBundle.deletingLastPathComponent().path) else {
                throw ApplicationUpdateInstallError.installLocationNotWritable
            }
            let directory = FileManager.default.temporaryDirectory
                .appendingPathComponent("OSXUtility-Updates", isDirectory: true)
                .appendingPathComponent(UUID().uuidString, isDirectory: true)
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            return UpdateWorkspace(directory: directory, bundleIdentifier: bundleID, publicKey: publicKey)
        }.value

        log("应用更新 \(application.name)：开始下载 \(downloadURL.absoluteString)")
        do {
            let archiveURL = try await ApplicationUpdateDownloadSession(
                directory: workspace.directory,
                fileExtension: downloadURL.pathExtension,
                expectedLength: update.archiveLength,
                progress: progress
            ).download(from: downloadURL)

            log("应用更新 \(application.name)：下载完成，开始校验 EdDSA 签名")
            try await Task.detached(priority: .utility) {
                try Self.verifyArchive(
                    archiveURL,
                    signature: signature,
                    publicKey: workspace.publicKey,
                    expectedLength: update.archiveLength
                )
                log("应用更新 \(application.name)：EdDSA 签名校验通过")
                let appURL = try Self.extractApplication(
                    from: archiveURL,
                    into: workspace.directory,
                    bundleIdentifier: workspace.bundleIdentifier
                )
                log("应用更新 \(application.name)：归档解压完成")
                log("应用更新 \(application.name)：开始执行应用替换安装")
                try Self.install(
                    appURL,
                    at: URL(fileURLWithPath: application.path, isDirectory: true),
                    bundleIdentifier: workspace.bundleIdentifier,
                    expectedVersion: update.latestVersion
                )
                log("应用更新 \(application.name)：应用安装并验证完成")
            }.value
            try await Self.removeWorkspace(workspace.directory)
            log("应用更新 \(application.name)：已删除下载包及临时文件")
        } catch {
            try? await Self.removeWorkspace(workspace.directory)
            log("应用更新 \(application.name)：失败并清理临时下载文件：\(error.localizedDescription)")
            throw error
        }
    }

    private static func verifyArchive(
        _ archiveURL: URL,
        signature: String,
        publicKey: String,
        expectedLength: Int64?
    ) throws {
        let values = try archiveURL.resourceValues(forKeys: [.fileSizeKey])
        guard let byteCount = values.fileSize.map(Int64.init), byteCount > 0,
              byteCount <= maximumArchiveSize,
              expectedLength == nil || expectedLength == byteCount,
              let signatureData = Data(base64Encoded: signature),
              let keyData = Data(base64Encoded: publicKey) else {
            throw ApplicationUpdateInstallError.invalidArchiveMetadata
        }
        let key = try Curve25519.Signing.PublicKey(rawRepresentation: keyData)
        let archiveData = try Data(contentsOf: archiveURL, options: .mappedIfSafe)
        guard key.isValidSignature(signatureData, for: archiveData) else {
            throw ApplicationUpdateInstallError.signatureVerificationFailed
        }
    }

    private static func extractApplication(
        from archiveURL: URL,
        into workspace: URL,
        bundleIdentifier: String
    ) throws -> URL {
        let extractionDirectory = workspace.appendingPathComponent("extracted", isDirectory: true)
        try FileManager.default.createDirectory(at: extractionDirectory, withIntermediateDirectories: true)

        switch archiveURL.pathExtension.lowercased() {
        case "zip":
            _ = try runProcess("/usr/bin/ditto", arguments: ["-x", "-k", archiveURL.path, extractionDirectory.path])
        case "dmg":
            try extractDiskImage(archiveURL, into: extractionDirectory)
        default:
            throw ApplicationUpdateInstallError.unsupportedArchive
        }

        guard let appURL = applicationBundle(in: extractionDirectory, bundleIdentifier: bundleIdentifier) else {
            throw ApplicationUpdateInstallError.updatedApplicationNotFound
        }
        return appURL
    }

    private static func extractDiskImage(_ archiveURL: URL, into destination: URL) throws {
        let mountPoint = destination.appendingPathComponent("mounted", isDirectory: true)
        try FileManager.default.createDirectory(at: mountPoint, withIntermediateDirectories: true)
        defer {
            _ = try? runProcess("/usr/bin/hdiutil", arguments: ["detach", mountPoint.path, "-quiet"])
        }

        _ = try runProcess("/usr/bin/hdiutil", arguments: [
            "attach", archiveURL.path, "-nobrowse", "-readonly", "-mountpoint", mountPoint.path
        ])
        guard let appURL = applicationBundle(in: mountPoint, bundleIdentifier: nil) else {
            throw ApplicationUpdateInstallError.updatedApplicationNotFound
        }
        let copiedApp = destination.appendingPathComponent(appURL.lastPathComponent, isDirectory: true)
        try FileManager.default.copyItem(at: appURL, to: copiedApp)
    }

    private static func applicationBundle(in root: URL, bundleIdentifier: String?) -> URL? {
        if root.pathExtension.lowercased() == "app",
           bundleIdentifier == nil || Bundle(url: root)?.bundleIdentifier == bundleIdentifier {
            return root
        }
        guard let enumerator = FileManager.default.enumerator(
            at: root,
            includingPropertiesForKeys: [.isDirectoryKey],
            options: [.skipsHiddenFiles]
        ) else { return nil }

        for case let candidate as URL in enumerator where candidate.pathExtension.lowercased() == "app" {
            if bundleIdentifier == nil || Bundle(url: candidate)?.bundleIdentifier == bundleIdentifier {
                return candidate
            }
            enumerator.skipDescendants()
        }
        return nil
    }

    private static func install(
        _ newApplication: URL,
        at destination: URL,
        bundleIdentifier: String,
        expectedVersion: String?
    ) throws {
        let parent = destination.deletingLastPathComponent()
        let backupApplication = parent.appendingPathComponent(".\(destination.lastPathComponent)\(backupSuffix)", isDirectory: true)
        guard FileManager.default.isWritableFile(atPath: parent.path) else {
            throw ApplicationUpdateInstallError.installLocationNotWritable
        }
        if FileManager.default.fileExists(atPath: backupApplication.path) {
            if !FileManager.default.fileExists(atPath: destination.path) {
                try FileManager.default.moveItem(at: backupApplication, to: destination)
            } else {
                guard Bundle(url: destination)?.bundleIdentifier == bundleIdentifier else {
                    throw ApplicationUpdateInstallError.backupAlreadyExists
                }
                do {
                    try verifyCodeSignature(destination)
                } catch {
                    let invalidApplication = parent.appendingPathComponent(".\(destination.lastPathComponent).osxutility-recovery-\(UUID().uuidString)", isDirectory: true)
                    try FileManager.default.moveItem(at: destination, to: invalidApplication)
                    do {
                        try FileManager.default.moveItem(at: backupApplication, to: destination)
                        try? FileManager.default.removeItem(at: invalidApplication)
                    } catch {
                        try? FileManager.default.moveItem(at: invalidApplication, to: destination)
                        throw ApplicationUpdateInstallError.backupAlreadyExists
                    }
                    throw ApplicationUpdateInstallError.postInstallVerificationFailed
                }
                try FileManager.default.removeItem(at: backupApplication)
            }
        }
        guard NSRunningApplication.runningApplications(withBundleIdentifier: bundleIdentifier).isEmpty else {
            throw ApplicationUpdateInstallError.applicationBecameRunning
        }
        guard let currentBundle = Bundle(url: destination),
              currentBundle.bundleIdentifier == bundleIdentifier,
              let replacementBundle = Bundle(url: newApplication),
              replacementBundle.bundleIdentifier == bundleIdentifier else {
            throw ApplicationUpdateInstallError.bundleIdentifierMismatch
        }
        if let expectedVersion,
           replacementBundle.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String != expectedVersion,
           replacementBundle.object(forInfoDictionaryKey: "CFBundleVersion") as? String != expectedVersion {
            throw ApplicationUpdateInstallError.versionMismatch(expected: expectedVersion)
        }
        let stagedApplication = parent.appendingPathComponent(".\(destination.lastPathComponent).osxutility-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: stagedApplication) }
        try FileManager.default.copyItem(at: newApplication, to: stagedApplication)
        try verifyCodeSignature(stagedApplication)
        try verifyStableTeamIdentifier(oldApplication: destination, newApplication: stagedApplication)

        try FileManager.default.moveItem(at: destination, to: backupApplication)
        do {
            try FileManager.default.moveItem(at: stagedApplication, to: destination)
            guard let installedBundle = Bundle(url: destination),
                  installedBundle.bundleIdentifier == bundleIdentifier else {
                throw ApplicationUpdateInstallError.postInstallVerificationFailed
            }
            try verifyCodeSignature(destination)
            try FileManager.default.removeItem(at: backupApplication)
        } catch {
            try? FileManager.default.removeItem(at: destination)
            try? FileManager.default.moveItem(at: backupApplication, to: destination)
            throw error
        }
    }

    private static func verifyCodeSignature(_ application: URL) throws {
        _ = try runProcess("/usr/bin/codesign", arguments: ["--verify", "--deep", "--strict", application.path])
    }

    private static func verifyStableTeamIdentifier(oldApplication: URL, newApplication: URL) throws {
        let oldOutput = try runProcess("/usr/bin/codesign", arguments: ["-dv", "--verbose=4", oldApplication.path])
        let newOutput = try runProcess("/usr/bin/codesign", arguments: ["-dv", "--verbose=4", newApplication.path])
        let oldTeam = teamIdentifier(in: oldOutput)
        let newTeam = teamIdentifier(in: newOutput)
        if let oldTeam, let newTeam, oldTeam != newTeam {
            throw ApplicationUpdateInstallError.signingTeamMismatch
        }
    }

    private static func teamIdentifier(in output: String) -> String? {
        output.split(separator: "\n").first { $0.hasPrefix("TeamIdentifier=") }
            .map { String($0.dropFirst("TeamIdentifier=".count)) }
            .flatMap { $0 == "not set" ? nil : $0 }
    }

    private static func runProcess(_ executable: String, arguments: [String]) throws -> String {
        let outputURL = FileManager.default.temporaryDirectory
            .appendingPathComponent("OSXUtility-update-command-\(UUID().uuidString).log")
        defer { try? FileManager.default.removeItem(at: outputURL) }
        guard FileManager.default.createFile(atPath: outputURL.path, contents: Data(), attributes: [.posixPermissions: 0o600]) else {
            throw ApplicationUpdateInstallError.commandOutputUnavailable
        }

        let process = Process()
        process.executableURL = URL(fileURLWithPath: executable)
        process.arguments = arguments
        process.standardInput = FileHandle.nullDevice
        let outputHandle = try FileHandle(forWritingTo: outputURL)
        process.standardOutput = outputHandle
        process.standardError = outputHandle
        do {
            try process.run()
            process.waitUntilExit()
            try outputHandle.close()
        } catch {
            try? outputHandle.close()
            throw error
        }

        let output = String(data: (try? Data(contentsOf: outputURL)) ?? Data(), encoding: .utf8) ?? ""
        guard process.terminationStatus == 0 else {
            throw ApplicationUpdateInstallError.commandFailed(executable: URL(fileURLWithPath: executable).lastPathComponent, output: output)
        }
        return output
    }

    private static func removeWorkspace(_ directory: URL) async throws {
        try await Task.detached(priority: .utility) {
            try FileManager.default.removeItem(at: directory)
        }.value
    }
}

private struct UpdateWorkspace: Sendable {
    let directory: URL
    let bundleIdentifier: String
    let publicKey: String
}

enum ApplicationUpdateInstallError: LocalizedError {
    case missingSignedArchive
    case insecureDownloadURL
    case invalidArchiveSize
    case missingPublicKey
    case invalidArchiveMetadata
    case signatureVerificationFailed
    case unsupportedArchive
    case updatedApplicationNotFound
    case installLocationNotWritable
    case applicationBecameRunning
    case bundleIdentifierMismatch
    case versionMismatch(expected: String)
    case backupAlreadyExists
    case signingTeamMismatch
    case postInstallVerificationFailed
    case commandOutputUnavailable
    case commandFailed(executable: String, output: String)
    case downloadFailed(String)

    var errorDescription: String? {
        switch self {
        case .missingSignedArchive: return "Sparkle 更新没有提供可验证的签名归档。"
        case .insecureDownloadURL: return "更新下载地址不是有效的 HTTPS 地址。"
        case .invalidArchiveSize: return "更新归档大小无效或超过 1.5 GB。"
        case .missingPublicKey: return "当前应用未嵌入 Sparkle EdDSA 公钥，已跳过自动安装。"
        case .invalidArchiveMetadata: return "更新归档的大小或签名格式无效。"
        case .signatureVerificationFailed: return "更新归档签名校验失败。"
        case .unsupportedArchive: return "当前仅支持自动安装 ZIP 和 DMG 应用归档。"
        case .updatedApplicationNotFound: return "更新归档中没有找到匹配的应用。"
        case .installLocationNotWritable: return "应用安装目录不可写，无法静默安装。"
        case .applicationBecameRunning: return "下载期间应用启动，已取消替换并保留当前版本。"
        case .bundleIdentifierMismatch: return "更新包的 Bundle ID 与已安装应用不匹配。"
        case .versionMismatch(let expected): return "更新包版本与更新源不匹配（预期 \(expected)）。"
        case .backupAlreadyExists: return "检测到未清理的应用备份，已停止替换以保护现有应用。"
        case .signingTeamMismatch: return "更新包的开发者签名团队与当前应用不一致。"
        case .postInstallVerificationFailed: return "安装后的应用校验失败。"
        case .commandOutputUnavailable: return "无法创建更新命令日志文件。"
        case .commandFailed(let executable, let output):
            return "更新命令 \(executable) 失败：\(output.trimmingCharacters(in: .whitespacesAndNewlines))"
        case .downloadFailed(let message): return "更新下载失败：\(message)"
        }
    }
}
