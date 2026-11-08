import Foundation

enum OSXClearRuleCatalog {
    static let rules = adieuRules + macAegisRules + aiMacCleanerRules

    private static let adieuRules: [OSXClearRule] = [
        rule("user-caches", "User application caches", "~/Library/Caches/*", .applicationCache, .caution, .adieu,
             "Quit the related app first. Cache files may be in use."),
        rule("user-logs", "Application logs", "~/Library/Logs/*", .logs, .caution, .adieu,
             "Logs can help diagnose app problems."),
        rule("xcode-derived", "Xcode DerivedData", "~/Library/Developer/Xcode/DerivedData/*", .developerCache, .safe, .adieu),
        rule("simulator-cache", "Xcode Simulator caches", "~/Library/Developer/CoreSimulator/Caches/*", .developerCache, .safe, .adieu,
             "Quit Xcode and Simulator before cleanup."),
        rule("xcode-archives", "Xcode Archives", "~/Library/Developer/Xcode/Archives/*", .developerCache, .caution, .adieu,
             "Archives may contain release builds and debug symbols."),
        rule("homebrew-downloads", "Homebrew download cache", "~/Library/Caches/Homebrew/downloads/*", .packageCache, .safe, .adieu)
    ]

    private static let macAegisRules: [OSXClearRule] = [
        rule("chrome-cache", "Chrome cache", "~/Library/Caches/Google/Chrome/*", .browserCache, .safe, .macAegis),
        rule("chrome-profile-cache", "Chrome profile cache", "~/Library/Application Support/Google/Chrome/Default/Cache/*", .browserCache, .caution, .macAegis,
             "Close Chrome first. Profile data is kept outside this cache folder."),
        rule("safari-cache", "Safari cache", "~/Library/Caches/com.apple.Safari/*", .browserCache, .safe, .macAegis),
        rule("firefox-cache", "Firefox HTTP cache", "~/Library/Caches/Firefox/Profiles/*/cache2/*", .browserCache, .safe, .macAegis),
        rule("edge-cache", "Edge cache", "~/Library/Caches/Microsoft Edge/*", .browserCache, .safe, .macAegis),
        rule("brave-cache", "Brave cache", "~/Library/Caches/BraveSoftware/*", .browserCache, .safe, .macAegis),
        rule("arc-cache", "Arc cache", "~/Library/Caches/company.thebrowser.Browser/*", .browserCache, .safe, .macAegis)
    ]

    private static let aiMacCleanerRules: [OSXClearRule] = [
        rule("swiftpm-cache", "Swift Package Manager cache", "~/Library/Caches/org.swift.swiftpm/*", .developerCache, .safe, .aiMacCleaner),
        rule("cocoapods-cache", "CocoaPods cache", "~/Library/Caches/CocoaPods/*", .developerCache, .safe, .aiMacCleaner),
        rule("npm-cache", "npm package cache", "~/.npm/_cacache/*", .packageCache, .safe, .aiMacCleaner),
        rule("yarn-cache", "Yarn cache", "~/Library/Caches/Yarn/*", .packageCache, .safe, .aiMacCleaner),
        rule("pnpm-cache", "pnpm package store", "~/Library/pnpm/store/*", .packageCache, .caution, .aiMacCleaner,
             "Packages will be downloaded again when needed."),
        rule("gradle-cache", "Gradle dependency cache", "~/.gradle/caches/*", .packageCache, .caution, .aiMacCleaner,
             "Dependencies will be downloaded again when needed."),
        rule("maven-cache", "Maven dependency cache", "~/.m2/repository/*", .packageCache, .caution, .aiMacCleaner,
             "Dependencies will be downloaded again when needed."),
        rule("pip-cache", "pip download cache", "~/.cache/pip/*", .packageCache, .safe, .aiMacCleaner),
        rule("uv-cache", "uv download cache", "~/.cache/uv/*", .packageCache, .safe, .aiMacCleaner),
        rule("cargo-registry-cache", "Cargo registry download cache", "~/.cargo/registry/cache/*", .packageCache, .safe, .aiMacCleaner),
        rule("jetbrains-cache", "JetBrains application caches", "~/Library/Caches/JetBrains/*", .applicationCache, .caution, .aiMacCleaner,
             "Close JetBrains applications first."),
        rule("vscode-cache", "Visual Studio Code cache", "~/Library/Caches/com.microsoft.VSCode/*", .applicationCache, .safe, .aiMacCleaner),
        rule("docker-logs", "Docker Desktop logs", "~/Library/Containers/com.docker.docker/Data/log/*", .logs, .caution, .aiMacCleaner,
             "Logs can help diagnose Docker problems.")
    ]

    private static func rule(
        _ id: String,
        _ name: String,
        _ path: String,
        _ category: OSXClearRule.Category,
        _ safety: OSXClearRule.SafetyLevel,
        _ module: OSXClearRule.Module,
        _ caution: String? = nil
    ) -> OSXClearRule {
        OSXClearRule(
            id: id,
            name: name,
            pathPattern: path,
            category: category,
            safetyLevel: safety,
            module: module,
            caution: caution
        )
    }
}
