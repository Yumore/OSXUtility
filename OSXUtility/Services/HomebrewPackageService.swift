import Foundation

struct HomebrewPackageService {
    func discover(log: @escaping @Sendable (String) -> Void) async throws -> [HomebrewPackage] {
        guard let brew = await brewExecutable() else {
            throw Self.failure("Homebrew is not installed.")
        }
        async let caskResult = run(
            brew: brew,
            arguments: ["list", "--cask", "--versions"],
            label: "List installed Homebrew Casks",
            log: log
        )
        async let formulaResult = run(
            brew: brew,
            arguments: ["list", "--formula", "--versions"],
            label: "List installed Homebrew Formulae",
            log: log
        )
        let (casks, formulae) = await (caskResult, formulaResult)
        guard casks.exitCode == 0, formulae.exitCode == 0 else {
            let failure = casks.exitCode != 0 ? casks : formulae
            throw Self.failure(failure.error.isEmpty ? failure.output : failure.error)
        }
        return parse(casks.output, kind: .cask) + parse(formulae.output, kind: .formula)
    }

    private func brewExecutable() async -> String? {
        if let systemBrew = await HomebrewCaskCatalog.preferredBrewCommand() {
            return systemBrew
        }
        let bundledBrew = AnnexHomebrewManager.brewExecutable.path
        return FileManager.default.isExecutableFile(atPath: bundledBrew) ? bundledBrew : nil
    }

    private func run(
        brew: String,
        arguments: [String],
        label: String,
        log: @escaping @Sendable (String) -> Void
    ) async -> (output: String, error: String, exitCode: Int32) {
        let environment = brew == AnnexHomebrewManager.brewExecutable.path
            ? AnnexHomebrewManager.annexEnvironmentOverrides
            : [:]
        return await HomebrewCommandRunner.run(
            executable: brew,
            arguments: arguments,
            operationLabel: label,
            environmentOverrides: environment,
            onOutput: log
        )
    }

    private func parse(_ output: String, kind: HomebrewPackage.Kind) -> [HomebrewPackage] {
        output.split(whereSeparator: \.isNewline).compactMap { line in
            let parts = line.split(whereSeparator: \.isWhitespace)
            guard let name = parts.first.map(String.init),
                  HomebrewCaskCatalog.isValidToken(name) else { return nil }
            let version = parts.dropFirst().map(String.init).joined(separator: " ")
            return HomebrewPackage(name: name, version: version, kind: kind)
        }
    }

    private static func failure(_ message: String) -> NSError {
        NSError(domain: "OSXUtility.HomebrewPackageService", code: 1, userInfo: [
            NSLocalizedDescriptionKey: message.isEmpty ? "Homebrew package listing failed." : message
        ])
    }
}
