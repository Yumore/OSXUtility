import Foundation

/// Installs a private Homebrew runtime on demand when no user-managed Homebrew is available.
enum AnnexHomebrewManager {
    static let tarballURL = "https://github.com/Homebrew/brew/tarball/main"
    static var annexEnvironmentOverrides: [String: String] {
        [
            "HOMEBREW_NO_BOOTSNAP": "1",
            "HOMEBREW_GIT_PATH": gitShimExecutable.path
        ]
    }

    private static let gitShimScript = """
    #!/bin/sh
    if [ "$1" = "--version" ]; then
      echo "git version 2.50.0"
      exit 0
    fi
    exit 1
    """

    static var homebrewDirectory: URL {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first!
            .appendingPathComponent("OSXUtility", isDirectory: true)
            .appendingPathComponent("Homebrew", isDirectory: true)
    }

    static var brewExecutable: URL {
        homebrewDirectory.appendingPathComponent("bin", isDirectory: true)
            .appendingPathComponent("brew")
    }

    static var caskroomDirectory: URL {
        homebrewDirectory.appendingPathComponent("Caskroom", isDirectory: true)
    }

    private static var gitShimExecutable: URL {
        homebrewDirectory.deletingLastPathComponent()
            .appendingPathComponent("git-shim", isDirectory: true)
            .appendingPathComponent("git")
    }

    static func ensureGitShim() throws {
        let fileManager = FileManager.default
        let shimURL = gitShimExecutable
        if fileManager.isExecutableFile(atPath: shimURL.path),
           let existingScript = try? String(contentsOf: shimURL, encoding: .utf8),
           existingScript == gitShimScript {
            return
        }
        let directory = shimURL.deletingLastPathComponent()
        try fileManager.createDirectory(
            at: directory,
            withIntermediateDirectories: true,
            attributes: [.posixPermissions: 0o700]
        )
        try fileManager.setAttributes([.posixPermissions: 0o700], ofItemAtPath: directory.path)
        try gitShimScript.write(to: shimURL, atomically: true, encoding: .utf8)
        try fileManager.setAttributes([.posixPermissions: 0o700], ofItemAtPath: shimURL.path)
    }

    static func ensureAvailable(onOutput: @escaping @Sendable (String) -> Void) async throws -> String {
        try await Task.detached(priority: .userInitiated) {
            try await installOrResolve(onOutput: onOutput)
        }.value
    }

    private static func installOrResolve(onOutput: @escaping @Sendable (String) -> Void) async throws -> String {
        if let systemBrew = systemBrewCommand() {
            onOutput("使用已安装的 Homebrew：\(systemBrew)")
            return systemBrew
        }

        let finalDirectory = homebrewDirectory
        let finalExecutable = brewExecutable
        if FileManager.default.isExecutableFile(atPath: finalExecutable.path) {
            let existing = await HomebrewCommandRunner.run(
                executable: finalExecutable.path,
                arguments: ["--version"],
                operationLabel: "Homebrew 检查",
                environmentOverrides: annexEnvironmentOverrides,
                onOutput: onOutput
            )
            if existing.exitCode == 0, existing.output.contains("Homebrew") {
                onOutput("使用 OSXUtility 内置 Homebrew")
                return finalExecutable.path
            }
            if caskroomHasEntries(at: finalDirectory) {
                throw failure("内置 Homebrew 无法运行；为保留已安装的 Cask，未覆盖现有目录。\n\(existing.output)")
            }
            onOutput("发现不完整的内置 Homebrew；将重新准备运行文件")
        }

        let fileManager = FileManager.default
        let parent = finalDirectory.deletingLastPathComponent()
        let stagingDirectory = parent.appendingPathComponent("Homebrew.staging-\(UUID().uuidString)", isDirectory: true)
        let backupDirectory = parent.appendingPathComponent("Homebrew.backup-\(UUID().uuidString)", isDirectory: true)
        let archiveURL = parent.appendingPathComponent("Homebrew-\(UUID().uuidString).tar.gz")
        defer {
            try? fileManager.removeItem(at: archiveURL)
            try? fileManager.removeItem(at: stagingDirectory)
        }

        do {
            try fileManager.createDirectory(at: parent, withIntermediateDirectories: true)
            onOutput("正在下载 Homebrew 运行文件…")
            let download = await HomebrewCommandRunner.run(
                executable: "/usr/bin/curl",
                arguments: ["--fail", "--location", "--retry", "2", "--connect-timeout", "30", "--progress-bar", "--output", archiveURL.path, tarballURL],
                operationLabel: "Homebrew 下载",
                onOutput: onOutput
            )
            guard download.exitCode == 0,
                  fileManager.fileExists(atPath: archiveURL.path) else {
                throw failure("下载 Homebrew 失败。\n\(download.output)")
            }

            try fileManager.createDirectory(at: stagingDirectory, withIntermediateDirectories: true)
            onOutput("正在解压 Homebrew…")
            let extraction = await HomebrewCommandRunner.run(
                executable: "/usr/bin/tar",
                arguments: ["-xzf", archiveURL.path, "--strip-components=1", "-C", stagingDirectory.path],
                operationLabel: "Homebrew 解压",
                onOutput: onOutput
            )
            guard extraction.exitCode == 0 else {
                throw failure("解压 Homebrew 失败。\n\(extraction.output)")
            }

            let stagedExecutable = stagingDirectory.appendingPathComponent("bin/brew")
            let verification = await HomebrewCommandRunner.run(
                executable: stagedExecutable.path,
                arguments: ["--version"],
                operationLabel: "Homebrew 验证",
                environmentOverrides: annexEnvironmentOverrides,
                onOutput: onOutput
            )
            guard verification.exitCode == 0,
                  verification.output.contains("Homebrew") else {
                throw failure("下载的 Homebrew 未能通过版本检查。\n\(verification.output)")
            }

            if fileManager.fileExists(atPath: finalDirectory.path),
               caskroomHasEntries(at: finalDirectory) {
                throw failure("现有内置 Homebrew 目录包含已安装的 Cask，无法安全替换；现有数据已保留。")
            }

            let hadPreviousDirectory = fileManager.fileExists(atPath: finalDirectory.path)
            if hadPreviousDirectory {
                try fileManager.moveItem(at: finalDirectory, to: backupDirectory)
            }
            do {
                try fileManager.moveItem(at: stagingDirectory, to: finalDirectory)
                let finalCheck = await HomebrewCommandRunner.run(
                    executable: finalExecutable.path,
                    arguments: ["--version"],
                    operationLabel: "Homebrew 验证",
                    environmentOverrides: annexEnvironmentOverrides,
                    onOutput: onOutput
                )
                guard finalCheck.exitCode == 0, finalCheck.output.contains("Homebrew") else {
                    throw failure("Homebrew 安装后的验证失败。\n\(finalCheck.output)")
                }
                if hadPreviousDirectory { try? fileManager.removeItem(at: backupDirectory) }
            } catch {
                try? fileManager.removeItem(at: finalDirectory)
                if hadPreviousDirectory, fileManager.fileExists(atPath: backupDirectory.path) {
                    try? fileManager.moveItem(at: backupDirectory, to: finalDirectory)
                }
                throw error
            }

            onOutput("OSXUtility 内置 Homebrew 已准备完成")
            return finalExecutable.path
        } catch {
            if error.localizedDescription.contains("已安装的 Cask") {
                onOutput("Homebrew 准备中止：已保留现有 Cask 数据")
            }
            throw error
        }
    }

    private static func systemBrewCommand() -> String? {
        ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
            .first(where: { FileManager.default.isExecutableFile(atPath: $0) })
    }

    private static func caskroomHasEntries(at directory: URL) -> Bool {
        guard let entries = try? FileManager.default.contentsOfDirectory(
            at: directory.appendingPathComponent("Caskroom", isDirectory: true),
            includingPropertiesForKeys: nil,
            options: [.skipsHiddenFiles]
        ) else { return false }
        return !entries.isEmpty
    }

    private static func failure(_ message: String) -> NSError {
        NSError(
            domain: "OSXUtility.AnnexHomebrewManager",
            code: 1,
            userInfo: [NSLocalizedDescriptionKey: message]
        )
    }
}
