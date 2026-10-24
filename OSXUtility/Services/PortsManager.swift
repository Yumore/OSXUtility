import Foundation
import SwiftUI
import OSLog
import Security
import AppKit

/// Manages all MacPorts operations
@MainActor
class PortsManager: ObservableObject {
    // MARK: - Shared State (across all windows)
    @Published var installedPorts: [Port] = []
    @Published var outdatedPorts: [Port] = []
    @Published var installedApplications: [InstalledApplication] = []
    @Published var isRefreshingApplications = false
    @Published private(set) var applicationUpdateResults: [String: [ApplicationUpdateResult]] = [:]
    @Published private(set) var isCheckingApplicationUpdates = false
    @Published private(set) var isAutomaticallyUpdatingApplications = false
    @Published private(set) var applicationUpdateProgress: [String: Int] = [:]
    @Published private(set) var applicationUpdatesCheckedAt: Date?
    @Published var state: PortOperationState = .idle
    @Published var consoleOutput: String = ""
    @Published var isMacPortsInstalled: Bool
    @Published var macPortsVersion: String = ""
    @Published private(set) var hasSavedAdministratorPassword = false
    @Published private(set) var activeOperationNames: [String] = []
    
    /// Global install queue - ports marked for installation from any window
    @Published var installQueue: [Port] = [] {
        didSet { persistInstallQueue() }
    }
    
    /// Last error message for user-facing alert
    @Published var lastError: String?
    
    private let portCommand = "/opt/local/bin/port"
    private let applicationCatalog = ApplicationCatalog()
    private let applicationUpdateChecker = ApplicationUpdateChecker()
    private let applicationUpdateInstaller = ApplicationUpdateInstaller()
    private var privilegedCommands: PrivilegedPortCommandBuilder {
        PrivilegedPortCommandBuilder(portCommand: portCommand)
    }
    nonisolated private static let logger = Logger(subsystem: Bundle.main.bundleIdentifier ?? "com.yumore.OSXUtility", category: "PortsManager")
    private static let installQueueKey = "persistedInstallQueue"
    private static let maxConsoleLength = 50_000
    private static let consoleFlushIntervalNanoseconds: UInt64 = 1_000_000_000
    private static let cacheCleanupSucceededMarker = "MACPORTS_UTILITY_CACHE_CLEANUP_SUCCEEDED"
    private static let cacheCleanupFailedMarker = "MACPORTS_UTILITY_CACHE_CLEANUP_FAILED"
    static let missingMacPortsInstallMessage = "MacPorts is required to install MacPorts ports, but it is not installed."
    static let missingHomebrewInstallMessage = "Homebrew is required to update this Cask, but it is not installed."
    nonisolated private static let administratorPasswordService = Bundle.main.bundleIdentifier ?? "OSXUtility"
    
    // Cached regex for parsing
    nonisolated private static let searchResultRegex = try! NSRegularExpression(pattern: #"^([a-zA-Z0-9._+\-]+)\s+@(\S+)\s+\(([^)]+)\)(?:\s+(.+))?$"#, options: [])
    nonisolated private static let installedPortRegex = try! NSRegularExpression(pattern: #"^(\S+)\s+@(\S+)"#, options: [])
    
    // MARK: - Cache
    
    private struct CacheEntry<T> {
        let value: T
        let timestamp: Date
        func isValid(ttl: TimeInterval) -> Bool { Date().timeIntervalSince(timestamp) < ttl }
    }
    
    /// TTL for cached data (5 minutes)
    private static let cacheTTL: TimeInterval = 300
    
    private var searchCache: [String: CacheEntry<[Port]>] = [:]
    private var categoryCache: [String: CacheEntry<[Port]>] = [:]
    private var portInfoCache: [String: CacheEntry<String>] = [:]
    private var consoleLogBuffer = ""
    private var consoleFlushTask: Task<Void, Never>?
    private var automaticApplicationUpdateTask: Task<Void, Never>?
    private var loggedOperations: [(id: UUID, name: String)] = []
    
    /// Invalidate all caches (after install/uninstall/update/sync)
    func invalidateCache() {
        searchCache.removeAll()
        categoryCache.removeAll()
        portInfoCache.removeAll()
        appendToConsole("Cache cleared")
    }
    
    /// Validates that a port name contains only safe characters (alphanumeric, dot, hyphen, underscore, plus)
    private static func isValidPortName(_ name: String) -> Bool {
        let allowed = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "._-+"))
        return !name.isEmpty && name.unicodeScalars.allSatisfy { allowed.contains($0) }
    }
    
    /// Builds one privileged command that removes ports first, then clears the cache for those ports.
    private func makeUninstallAndCacheCleanupCommand(portNames: [String]) -> String {
        let uninstallCommands = privilegedCommands.command(action: "uninstall", portNames: portNames)
        let cleanCommands = privilegedCommands.command(action: "clean --all", portNames: portNames)

        return "\(uninstallCommands) && if \(cleanCommands); then echo \(Self.cacheCleanupSucceededMarker); else echo \(Self.cacheCleanupFailedMarker); fi"
    }

    private func didClearPortCache(_ output: String) -> Bool {
        output.contains(Self.cacheCleanupSucceededMarker)
    }
    
    init() {
        // This single local path check keeps the initial MacPorts UI state accurate.
        isMacPortsInstalled = FileManager.default.fileExists(atPath: portCommand)

        // Restore persisted install queue
        if let names = UserDefaults.standard.stringArray(forKey: Self.installQueueKey) {
            installQueue = names.map { Port(name: $0) }
        }
        
        Task { [weak self] in
            guard let self else { return }
            let hasSavedPassword = await Task.detached(priority: .utility) {
                (try? Self.loadAdministratorPassword()) != nil
            }.value
            self.hasSavedAdministratorPassword = hasSavedPassword
            if self.isMacPortsInstalled {
                await self.fetchMacPortsVersion()
                await self.refreshInstalledPorts()
            }
        }
    }
    
    private func persistInstallQueue() {
        let names = installQueue.map { $0.name }
        UserDefaults.standard.set(names, forKey: Self.installQueueKey)
    }

    func rememberAdministratorPassword(_ password: String) async throws {
        guard !password.isEmpty else {
            throw Self.administratorPasswordError("请输入管理员密码。")
        }

        let script = await makePrivilegedScript(for: "/usr/bin/id -u", passwordOverride: password)
        let (output, error) = await runAppleScript(script)
        guard error.isEmpty, output.trimmingCharacters(in: .whitespacesAndNewlines) == "0" else {
            throw Self.administratorPasswordError("密码验证失败，请确认密码正确且当前账户具有管理员权限。")
        }

        try await Task.detached(priority: .utility) {
            try Self.storeAdministratorPassword(password)
        }.value
        hasSavedAdministratorPassword = true
    }

    func forgetAdministratorPassword() async throws {
        try await Task.detached(priority: .utility) {
            try Self.deleteAdministratorPassword()
        }.value
        hasSavedAdministratorPassword = false
    }

    nonisolated private static func administratorPasswordQuery() -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: administratorPasswordService,
            kSecAttrAccount as String: NSUserName()
        ]
    }

    nonisolated private static func loadAdministratorPassword() throws -> String? {
        var query = administratorPasswordQuery()
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne

        var result: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        guard status != errSecItemNotFound else { return nil }
        guard status == errSecSuccess else {
            throw administratorPasswordError(for: status)
        }
        guard let data = result as? Data,
              let password = String(data: data, encoding: .utf8) else {
            throw administratorPasswordError("钥匙串中的管理员密码无法读取。")
        }
        return password
    }

    nonisolated private static func storeAdministratorPassword(_ password: String) throws {
        let query = administratorPasswordQuery()
        let attributes = [kSecValueData as String: Data(password.utf8)] as CFDictionary
        let updateStatus = SecItemUpdate(query as CFDictionary, attributes)

        if updateStatus == errSecItemNotFound {
            var insertQuery = query
            insertQuery[kSecValueData as String] = Data(password.utf8)
            let insertStatus = SecItemAdd(insertQuery as CFDictionary, nil)
            guard insertStatus == errSecSuccess else {
                throw administratorPasswordError(for: insertStatus)
            }
        } else if updateStatus != errSecSuccess {
            throw administratorPasswordError(for: updateStatus)
        }
    }

    nonisolated private static func deleteAdministratorPassword() throws {
        let status = SecItemDelete(administratorPasswordQuery() as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else {
            throw administratorPasswordError(for: status)
        }
    }

    nonisolated private static func administratorPasswordError(for status: OSStatus) -> NSError {
        let message = SecCopyErrorMessageString(status, nil) as String?
            ?? "钥匙串操作失败（\(status)）。"
        return administratorPasswordError(message)
    }

    nonisolated private static func administratorPasswordError(_ message: String) -> NSError {
        NSError(
            domain: "OSXUtility.AdministratorPassword",
            code: 1,
            userInfo: [NSLocalizedDescriptionKey: message]
        )
    }

    // MARK: - MacPorts Installation Check
    
    func checkMacPortsInstallation() async {
        let portCommand = self.portCommand
        isMacPortsInstalled = await Task.detached(priority: .utility) {
            FileManager.default.fileExists(atPath: portCommand)
        }.value
        
        if isMacPortsInstalled {
            await fetchMacPortsVersion()
        }
    }
    
    private func fetchMacPortsVersion() async {
        let (output, error) = await runCommand([portCommand, "version"])
        guard error.isEmpty else {
            appendToConsole("Unable to read MacPorts version: \(error)")
            return
        }
        macPortsVersion = output.trimmingCharacters(in: .whitespacesAndNewlines)
    }
    
    // MARK: - Install Queue Management
    
    /// Add ports to the global install queue
    func addToInstallQueue(_ ports: [Port]) {
        for port in ports {
            if !installQueue.contains(where: { $0.id == port.id }) && !port.isInstalled {
                installQueue.append(port)
            }
        }
        appendToConsole("Added \(ports.count) port(s) to install queue. Total: \(installQueue.count)")
    }
    
    /// Remove ports from the install queue
    func removeFromInstallQueue(_ ports: [Port]) {
        let idsToRemove = Set(ports.map { $0.id })
        installQueue.removeAll { idsToRemove.contains($0.id) }
    }
    
    /// Clear the entire install queue
    func clearInstallQueue() {
        installQueue.removeAll()
    }
    
    /// Install all ports in the queue
    func installQueuedPorts() async {
        guard !installQueue.isEmpty else { return }
        guard !state.isLoading else {
            lastError = "Another operation is in progress. Please wait."
            return
        }
        let portsToInstall = installQueue
        await installPorts(portsToInstall)
        // Remove only successfully installed ports from queue
        let installedNames = Set(installedPorts.map { $0.name })
        installQueue.removeAll { installedNames.contains($0.name) }
    }
    
    // MARK: - Search
    
    /// Search all ports in a given category
    func searchPortsByCategory(_ category: String) async -> [Port] {
        // Check cache first
        if let cached = categoryCache[category], cached.isValid(ttl: Self.cacheTTL) {
            appendToConsole("Using cached results for category '\(category)' (\(cached.value.count) ports)")
            let currentInstalledPorts = installedPorts
            let cachedPorts = cached.value
            return await Task.detached(priority: .utility) {
                Self.enrichWithInstalledStatus(cachedPorts, installedPorts: currentInstalledPorts)
            }.value
        }
        
        appendToConsole("Loading ports in category '\(category)'...")
        
        let (output, error) = await runCommand([portCommand, "search", "--category", "--glob", category])
        
        if !error.isEmpty && !error.contains("Warning") {
            appendToConsole("Error: \(error)")
            return []
        }
        
        let ports = await Task.detached(priority: .utility) {
            output.components(separatedBy: "\n").compactMap(Self.parseSearchResult)
        }.value
        
        // Cache raw results (without installed status, so it stays reusable)
        categoryCache[category] = CacheEntry(value: ports, timestamp: Date())
        
        let currentInstalledPorts = installedPorts
        let enriched = await Task.detached(priority: .utility) {
            Self.enrichWithInstalledStatus(ports, installedPorts: currentInstalledPorts)
        }.value
        
        appendToConsole("Found \(enriched.count) ports in category '\(category)'")
        return enriched
    }
    
    /// Search ports and return results (for per-window state)
    /// This does NOT modify the shared searchResults property
    func searchPortsReturningResults(query: String) async -> [Port] {
        guard !query.isEmpty else {
            return []
        }
        
        let cacheKey = query.lowercased()
        
        // Check cache first
        if let cached = searchCache[cacheKey], cached.isValid(ttl: Self.cacheTTL) {
            appendToConsole("Using cached results for '\(query)' (\(cached.value.count) ports)")
            let currentInstalledPorts = installedPorts
            let cachedPorts = cached.value
            return await Task.detached(priority: .utility) {
                Self.enrichWithInstalledStatus(cachedPorts, installedPorts: currentInstalledPorts)
            }.value
        }
        
        appendToConsole("Searching for '\(query)'...")
        
        // Search for ports matching the query
        // Escape glob metacharacters in user input
        let safeQuery = query
            .replacingOccurrences(of: "*", with: "[*]")
            .replacingOccurrences(of: "?", with: "[?]")
            .replacingOccurrences(of: "[", with: "[[]")
            .replacingOccurrences(of: "]", with: "[]]")
        let (output, error) = await runCommand([portCommand, "search", "--name", "--glob", "*\(safeQuery)*"])
        
        if !error.isEmpty && !error.contains("Warning") {
            appendToConsole("Error: \(error)")
            return []
        }
        
        let ports = await Task.detached(priority: .utility) {
            output.components(separatedBy: "\n").compactMap(Self.parseSearchResult)
        }.value
        
        // Cache raw results
        searchCache[cacheKey] = CacheEntry(value: ports, timestamp: Date())
        
        // Check which ones are installed
        let currentInstalledPorts = installedPorts
        let enriched = await Task.detached(priority: .utility) {
            Self.enrichWithInstalledStatus(ports, installedPorts: currentInstalledPorts)
        }.value
        
        appendToConsole("Found \(enriched.count) ports matching '\(query)'")
        return enriched
    }
    
    /// Enrich ports with current installed status
    nonisolated private static func enrichWithInstalledStatus(
        _ ports: [Port],
        installedPorts: [Port]
    ) -> [Port] {
        let installedPortsByName = Dictionary(
            installedPorts.map { ($0.name, $0) },
            uniquingKeysWith: { first, _ in first }
        )

        return ports.map { port in
            var p = port
            guard let installedPort = installedPortsByName[port.name] else {
                p.isInstalled = false
                p.installedVersion = nil
                p.hasUpdate = false
                return p
            }

            p.isInstalled = true
            p.installedVersion = installedPort.installedVersion
            p.hasUpdate = installedPort.hasUpdate
            return p
        }
    }
    
    nonisolated private static func parseSearchResult(_ line: String) -> Port? {
        // Format: "portname @version (categories)"
        // Description on same or next line
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty else { return nil }
        
        // Match pattern: name @version (categories)
        // Name restricted to safe characters: alphanumeric, dot, hyphen, underscore, plus
        guard let match = searchResultRegex.firstMatch(in: trimmed, options: [], range: NSRange(trimmed.startIndex..., in: trimmed)) else {
            return nil
        }
        
        guard let nameRange = Range(match.range(at: 1), in: trimmed),
              let versionRange = Range(match.range(at: 2), in: trimmed),
              let categoriesRange = Range(match.range(at: 3), in: trimmed) else {
            return nil
        }
        
        let name = String(trimmed[nameRange])
        let version = String(trimmed[versionRange])
        let categoriesStr = String(trimmed[categoriesRange])
        let categories = categoriesStr.components(separatedBy: ", ")
        
        var summary = ""
        if match.range(at: 4).location != NSNotFound,
           let range = Range(match.range(at: 4), in: trimmed) {
            summary = String(trimmed[range])
        }
        
        return Port(
            name: name,
            version: version,
            summary: summary,
            categories: categories
        )
    }
    
    // MARK: - Installed Ports
    
    func refreshInstalledPorts() async {
        appendToConsole("Refreshing installed ports...")
        
        let (output, error) = await runCommand([portCommand, "installed"])
        guard error.isEmpty else {
            appendToConsole("Unable to refresh installed ports: \(error)")
            return
        }

        let ports = await Task.detached(priority: .utility) {
            output.components(separatedBy: "\n").compactMap(Self.parseInstalledPort)
        }.value
        
        installedPorts = ports
        appendToConsole("Found \(ports.count) installed ports")
        
        // Only check for updates if no other operation is in progress
        if !state.isLoading {
            await checkForUpdates()
        }

        await refreshApplications()
    }

    /// Refreshes app bundles and their ownership without changing any installed applications.
    func refreshApplications() async {
        guard !isRefreshingApplications else { return }
        isRefreshingApplications = true
        defer { isRefreshingApplications = false }

        do {
            let applicationRoots = [
                URL(fileURLWithPath: "/Applications", isDirectory: true),
                FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Applications", isDirectory: true)
            ]
            for message in await applicationUpdateInstaller.recoverInterruptedInstalls(in: applicationRoots) {
                appendToConsole(message)
            }
            installedApplications = try await applicationCatalog.scan()
            let applicationPaths = Set(installedApplications.map(\.path))
            applicationUpdateResults = applicationUpdateResults.filter { applicationPaths.contains($0.key) }
            appendToConsole("Found \(installedApplications.count) applications in /Applications and ~/Applications")
        } catch {
            let message = "Unable to scan applications: \(error.localizedDescription)"
            lastError = message
            appendToConsole(message)
            Self.logger.error("\(message)")
        }
    }

    func checkSoftwareUpdates() async {
        guard !isCheckingApplicationUpdates,
              !isRefreshingApplications,
              !isAutomaticallyUpdatingApplications,
              !state.isLoading else { return }
        isCheckingApplicationUpdates = true
        defer { isCheckingApplicationUpdates = false }
        appendToConsole("Checking software updates...")

        if isMacPortsInstalled {
            await refreshInstalledPorts()
        } else {
            await refreshApplications()
        }

        let results = await applicationUpdateChecker.check(applications: installedApplications)
        applicationUpdateResults = results
        applicationUpdatesCheckedAt = Date()
        appendToConsole("Software update check completed; found \(outdatedApplicationsCount) application update(s)")
        scheduleAutomaticApplicationUpdates()
    }

    private func scheduleAutomaticApplicationUpdates() {
        guard automaticApplicationUpdateTask == nil else { return }
        var scheduledOperations = Set<String>()
        let candidates = installedApplications.compactMap { application -> (InstalledApplication, ApplicationUpdateResult)? in
            let available = applicationUpdates(for: application).filter(\.isAvailable)
            guard let update = available.max(by: isOlderUpdate), isAutomaticallyInstallable(update, for: application) else {
                return nil
            }
            let operationKey: String
            switch update.source {
            case .homebrew:
                operationKey = "homebrew:\(update.caskToken ?? application.path)"
            case .macPorts:
                operationKey = "macports:\(application.portName ?? application.path)"
            case .sparkle:
                operationKey = "sparkle:\(application.path)"
            case .appStore:
                return nil
            }
            guard scheduledOperations.insert(operationKey).inserted else { return nil }
            return (application, update)
        }

        logAutomaticUpdateDeferrals()
        guard !candidates.isEmpty else { return }
        automaticApplicationUpdateTask = Task { [weak self] in
            guard let self else { return }
            await self.performAutomaticApplicationUpdates(candidates)
            self.automaticApplicationUpdateTask = nil
        }
    }

    private func isAutomaticallyInstallable(_ update: ApplicationUpdateResult, for application: InstalledApplication) -> Bool {
        switch update.source {
        case .sparkle:
            return update.downloadURL != nil && update.archiveSignature != nil
        case .homebrew:
            return update.caskToken.map(HomebrewCaskCatalog.isInstalled) ?? false
        case .macPorts:
            return hasSavedAdministratorPassword
                && application.portName != nil
                && outdatedPorts.contains { $0.name == application.portName }
        case .appStore:
            return false
        }
    }

    private func isOlderUpdate(_ lhs: ApplicationUpdateResult, _ rhs: ApplicationUpdateResult) -> Bool {
        guard let left = lhs.latestVersion, let right = rhs.latestVersion else {
            return lhs.latestVersion == nil && rhs.latestVersion != nil
        }
        let comparison = left.compare(right, options: .numeric)
        return comparison == .orderedAscending
            || (comparison == .orderedSame && lhs.source.title > rhs.source.title)
    }

    private func logAutomaticUpdateDeferrals() {
        for application in installedApplications {
            for update in applicationUpdates(for: application) where update.isAvailable {
                switch update.source {
                case .sparkle where update.downloadURL == nil || update.archiveSignature == nil:
                    appendToConsole("自动更新跳过 \(application.name)：Sparkle 更新包没有可验证的 HTTPS 归档签名")
                case .macPorts where !hasSavedAdministratorPassword:
                    appendToConsole("自动更新跳过 \(application.name)：MacPorts 更新需要管理员凭据，且钥匙串中没有已保存的密码")
                case .appStore:
                    appendToConsole("自动更新跳过 \(application.name)：App Store 查询只提供版本信息，无法通过公开接口静默安装")
                default:
                    break
                }
            }
        }
    }

    private func performAutomaticApplicationUpdates(
        _ candidates: [(InstalledApplication, ApplicationUpdateResult)]
    ) async {
        isAutomaticallyUpdatingApplications = true
        appendToConsole("开始后台自动更新：共 \(candidates.count) 个应用")
        defer {
            isAutomaticallyUpdatingApplications = false
            applicationUpdateProgress.removeAll()
        }

        for (application, update) in candidates {
            guard !Task.isCancelled else { break }
            if let bundleIdentifier = application.bundleIdentifier,
               !NSRunningApplication.runningApplications(withBundleIdentifier: bundleIdentifier).isEmpty {
                appendToConsole("自动更新跳过 \(application.name)：应用当前正在运行")
                continue
            }

            switch update.source {
            case .sparkle:
                await automaticallyInstallSparkleUpdate(application, update: update)
            case .homebrew:
                guard let token = update.caskToken else { continue }
                _ = await withOperationLog(
                    "后台自动更新 \(application.name)（Homebrew Cask \(token)）",
                    operation: { await self.updateHomebrewCask(token, automatically: true) },
                    failureMessage: { $0 ? nil : "Homebrew Cask 更新失败；请查看前面的命令输出。" }
                )
            case .macPorts:
                guard hasSavedAdministratorPassword,
                      let portName = application.portName,
                      let port = outdatedPorts.first(where: { $0.name == portName }) else { continue }
                _ = await withOperationLog(
                    "后台自动更新 \(application.name)（MacPorts \(portName)）",
                    operation: { await self.updatePort(port, automatically: true) },
                    failureMessage: { $0 ? nil : "MacPorts 更新失败；请查看前面的命令输出。" }
                )
            case .appStore:
                break
            }
        }

        await refreshApplications()
        let refreshedResults = await applicationUpdateChecker.check(
            applications: installedApplications,
            forceRefreshCatalog: true
        )
        applicationUpdateResults = refreshedResults
        applicationUpdatesCheckedAt = Date()
        appendToConsole("后台自动更新流程完成；目前仍有 \(outdatedApplicationsCount) 个应用可更新")
    }

    private func automaticallyInstallSparkleUpdate(
        _ application: InstalledApplication,
        update: ApplicationUpdateResult
    ) async {
        let path = application.path
        applicationUpdateProgress[path] = 0
        state = .updating(portName: application.name)
        defer {
            applicationUpdateProgress[path] = nil
            if case .updating = state { state = .idle }
        }

        do {
            try await withOperationLog("后台更新应用 \(application.name)", operation: {
                try await applicationUpdateInstaller.downloadAndInstall(
                    application: application,
                    update: update,
                    progress: { percentage in
                        Task { @MainActor [weak self] in
                            guard let self, self.applicationUpdateProgress[path] != nil else { return }
                            self.applicationUpdateProgress[path] = percentage
                        }
                    },
                    log: { [weak self] message in
                        Task { @MainActor in self?.appendToConsole(message) }
                    }
                )
            })
        } catch {
            Self.logger.error("Background update failed for \(application.name): \(error.localizedDescription)")
        }
    }

    func applicationUpdates(for application: InstalledApplication) -> [ApplicationUpdateResult] {
        var results = applicationUpdateResults[application.path] ?? []
        if let portName = application.portName {
            if let port = outdatedPorts.first(where: { $0.name == portName }) {
                results.append(.macPorts(port))
            } else if let port = installedPorts.first(where: { $0.name == portName }) {
                results.append(ApplicationUpdateResult(
                    source: .macPorts,
                    status: .current,
                    installedVersion: port.installedVersion ?? port.version,
                    latestVersion: port.installedVersion ?? port.version,
                    updateURL: nil,
                    downloadURL: nil,
                    archiveSignature: nil,
                    archiveLength: nil,
                    caskToken: nil,
                    message: "MacPorts 未发现更高版本。"
                ))
            }
        }
        return results.sorted { $0.source.title < $1.source.title }
    }

    func applicationUpdate(for application: InstalledApplication) -> ApplicationUpdateResult? {
        let results = applicationUpdates(for: application)
        let available = results.filter { result in
            guard result.isAvailable else { return false }
            switch result.source {
            case .macPorts:
                return application.portName != nil
            case .homebrew:
                guard let token = result.caskToken else { return false }
                return HomebrewCaskCatalog.isInstalled(token)
            case .sparkle:
                return result.updateURL != nil
            case .appStore:
                return true
            }
        }
        if !available.isEmpty {
            return available.max { lhs, rhs in
                guard let leftVersion = lhs.latestVersion, let rightVersion = rhs.latestVersion else {
                    return lhs.latestVersion == nil && rhs.latestVersion != nil
                }
                let comparison = leftVersion.compare(rightVersion, options: .numeric)
                return comparison == .orderedAscending
                    || (comparison == .orderedSame && lhs.source.title > rhs.source.title)
            }
        }
        return nil
    }

    var outdatedApplicationsCount: Int {
        installedApplications.filter { application in
            applicationUpdates(for: application).contains(where: \.isAvailable)
        }.count
    }

    @discardableResult
    func updateHomebrewCask(_ token: String, automatically: Bool = false) async -> Bool {
        guard !state.isLoading else {
            if automatically {
                appendToConsole("Homebrew 自动更新跳过 \(token)：另一个操作正在运行")
            } else {
                lastError = "Another operation is in progress. Please wait."
            }
            return false
        }
        guard HomebrewCaskCatalog.isValidToken(token), HomebrewCaskCatalog.isInstalled(token) else {
            let message = "Could not verify an installed Homebrew Cask for this application."
            if automatically { appendToConsole("Homebrew 自动更新跳过 \(token)：\(message)") }
            else { lastError = message }
            return false
        }
        guard let brewCommand = ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
            .first(where: { FileManager.default.isExecutableFile(atPath: $0) }) else {
            if automatically { appendToConsole("Homebrew 自动更新跳过 \(token)：\(Self.missingHomebrewInstallMessage)") }
            else { lastError = Self.missingHomebrewInstallMessage }
            return false
        }

        state = .updating(portName: "Homebrew Cask \(token)")
        appendToConsole("\(automatically ? "后台自动更新" : "Updating") Homebrew Cask \(token)...")
        let (output, error, exitCode) = await runExternalCommand(
            executable: brewCommand,
            arguments: ["upgrade", "--cask", "--greedy", token]
        )
        guard exitCode == 0 else {
            let message = error.isEmpty ? output : error
            state = automatically ? .idle : .error(message: message)
            if !automatically { lastError = "Failed to update Homebrew Cask \(token): \(message)" }
            appendToConsole("Homebrew update failed for \(token): \(message)")
            Self.logger.error("Homebrew Cask update failed for \(token): \(message)")
            return false
        }

        appendToConsole(output)
        appendToConsole("Homebrew Cask \(token) updated")
        var cleanupSucceeded = true
        if automatically {
            cleanupSucceeded = await removeHomebrewCaskDownload(token, using: brewCommand)
        }
        state = .idle
        if automatically {
            await refreshApplications()
        } else {
            await checkSoftwareUpdates()
        }
        return cleanupSucceeded
    }

    private func removeHomebrewCaskDownload(_ token: String, using brewCommand: String) async -> Bool {
        let (cacheOutput, cacheError, cacheStatus) = await runExternalCommand(
            executable: brewCommand,
            arguments: ["--cache"]
        )
        let (downloadOutput, downloadError, downloadStatus) = await runExternalCommand(
            executable: brewCommand,
            arguments: ["--cache", "--cask", token]
        )
        guard cacheStatus == 0, downloadStatus == 0 else {
            let detail = [cacheError, downloadError, cacheOutput, downloadOutput]
                .filter { !$0.isEmpty }
                .joined(separator: "\n")
            appendToConsole("Homebrew Cask \(token) 更新成功，但无法定位下载缓存：\(detail)")
            return false
        }

        let cacheRoot = URL(fileURLWithPath: cacheOutput.trimmingCharacters(in: .whitespacesAndNewlines), isDirectory: true)
            .standardizedFileURL
        let packageURL = URL(fileURLWithPath: downloadOutput.trimmingCharacters(in: .whitespacesAndNewlines))
            .standardizedFileURL
        guard packageURL.path.hasPrefix(cacheRoot.path + "/") else {
            appendToConsole("Homebrew Cask \(token) 更新成功；下载缓存路径不在 Homebrew 缓存目录内")
            return false
        }
        guard FileManager.default.fileExists(atPath: packageURL.path) else {
            appendToConsole("Homebrew Cask \(token) 下载包已由 Homebrew 自动清理")
            return true
        }
        guard let attributes = try? FileManager.default.attributesOfItem(atPath: packageURL.path),
              attributes[.type] as? FileAttributeType == .typeRegular else {
            appendToConsole("Homebrew Cask \(token) 更新成功；缓存目标不是单个普通文件，未删除")
            return false
        }
        do {
            try FileManager.default.removeItem(at: packageURL)
            appendToConsole("已删除 Homebrew Cask \(token) 下载包：\(packageURL.path)")
            return true
        } catch {
            appendToConsole("删除 Homebrew Cask \(token) 下载包失败：\(error.localizedDescription)")
            return false
        }
    }

    func installHomebrewCask(_ token: String) async {
        await performHomebrewCaskOperation(token, action: "install", state: .installing(portName: "Homebrew Cask \(token)"))
    }

    func uninstallHomebrewCask(_ token: String) async {
        await performHomebrewCaskOperation(token, action: "uninstall", state: .uninstalling(portName: "Homebrew Cask \(token)"))
    }

    private func performHomebrewCaskOperation(_ token: String, action: String, state operationState: PortOperationState) async {
        guard !state.isLoading else {
            lastError = "Another operation is in progress. Please wait."
            return
        }
        guard HomebrewCaskCatalog.isValidToken(token) else {
            lastError = "The Homebrew Cask identifier is invalid."
            return
        }
        guard let brewCommand = ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
            .first(where: { FileManager.default.isExecutableFile(atPath: $0) }) else {
            lastError = Self.missingHomebrewInstallMessage
            return
        }

        state = operationState
        appendToConsole("Homebrew Cask \(action): \(token)...")
        let (output, error, exitCode) = await runExternalCommand(
            executable: brewCommand,
            arguments: [action, "--cask", token]
        )
        guard exitCode == 0 else {
            let message = error.isEmpty ? output : error
            state = .error(message: message)
            lastError = "Failed to \(action) Homebrew Cask \(token): \(message)"
            appendToConsole("Homebrew Cask \(action) failed: \(message)")
            return
        }

        appendToConsole(output)
        appendToConsole("Homebrew Cask \(token) \(action) completed")
        state = .idle
        await refreshApplications()
    }
    
    nonisolated private static func parseInstalledPort(_ line: String) -> Port? {
        // Format: "  portname @version_revision+variants (active)"
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty, !trimmed.hasPrefix("The following") else { return nil }
        
        guard let match = installedPortRegex.firstMatch(in: trimmed, options: [], range: NSRange(trimmed.startIndex..., in: trimmed)) else {
            return nil
        }
        
        guard let nameRange = Range(match.range(at: 1), in: trimmed),
              let versionRange = Range(match.range(at: 2), in: trimmed) else {
            return nil
        }
        
        let name = String(trimmed[nameRange])
        let version = String(trimmed[versionRange])
        
        return Port(
            name: name,
            version: version,
            isInstalled: true,
            installedVersion: version
        )
    }
    
    // MARK: - Updates
    
    func checkForUpdates() async {
        state = .checkingUpdates
        appendToConsole("Checking for outdated ports...")
        
        let (output, error) = await runCommand([portCommand, "outdated"])
        guard error.isEmpty || error.contains("Warning") else {
            let message = "Unable to check for updates: \(error)"
            state = .error(message: message)
            lastError = message
            appendToConsole(message)
            Self.logger.error("Update check failed: \(error)")
            return
        }
        
        let ports = await Task.detached(priority: .utility) {
            output.components(separatedBy: "\n").compactMap(Self.parseOutdatedPort)
        }.value
        
        outdatedPorts = ports
        applyUpdateStatus(toInstalledPorts: ports)
        state = .idle
        appendToConsole("Found \(ports.count) outdated ports")
    }

    /// Mirrors update availability onto installed ports so every view can show the same status.
    private func applyUpdateStatus(toInstalledPorts updates: [Port]) {
        let updatesByName = Dictionary(
            updates.map { ($0.name, $0) },
            uniquingKeysWith: { first, _ in first }
        )

        installedPorts = installedPorts.map { installedPort in
            var port = installedPort
            guard let update = updatesByName[port.name] else {
                port.version = installedPort.installedVersion ?? installedPort.version
                port.hasUpdate = false
                return port
            }

            port.version = update.version
            port.installedVersion = update.installedVersion ?? installedPort.version
            port.hasUpdate = true
            return port
        }
    }
    
    nonisolated private static func parseOutdatedPort(_ line: String) -> Port? {
        // Format: "portname                       currentversion < newversion"
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty,
              !trimmed.hasPrefix("No"),
              !trimmed.hasPrefix("The following") else { return nil }
        
        let components = trimmed.split(separator: " ").map { String($0) }
        // Expect: name currentVersion < newVersion
        guard components.count >= 4,
              components.contains("<") else { return nil }
        
        let name = components[0]
        let currentVersion = components[1]
        // newVersion is the component after "<"
        guard let arrowIndex = components.firstIndex(of: "<"),
              arrowIndex + 1 < components.count else { return nil }
        let newVersion = components[arrowIndex + 1]
        
        return Port(
            name: name,
            version: newVersion,
            isInstalled: true,
            installedVersion: currentVersion,
            hasUpdate: true
        )
    }
    
    // MARK: - Install/Uninstall/Update
    
    /// Install multiple ports with a single password prompt
    func installPorts(_ ports: [Port]) async {
        guard !ports.isEmpty else { return }
        guard !state.isLoading else {
            lastError = "Another operation is in progress. Please wait."
            Self.logger.warning("installPorts blocked: another operation is in progress")
            return
        }
        guard isMacPortsInstalled else {
            state = .error(message: Self.missingMacPortsInstallMessage)
            lastError = Self.missingMacPortsInstallMessage
            appendToConsole(Self.missingMacPortsInstallMessage)
            return
        }
        
        let portNames = ports.map { $0.name }
        let invalidNames = portNames.filter { !Self.isValidPortName($0) }
        if !invalidNames.isEmpty {
            state = .error(message: "Invalid port name(s): \(invalidNames.joined(separator: ", "))")
            appendToConsole("Rejected install — invalid port name(s): \(invalidNames.joined(separator: ", "))")
            return
        }
        
        state = .installing(portName: portNames.joined(separator: ", "))
        appendToConsole("Installing \(portNames.count) port(s): \(portNames.joined(separator: ", "))...")
        
        // Build a single command using quoted form of each port name
        let commands = privilegedCommands.command(action: "install", portNames: portNames)
        let script = await makePrivilegedScript(for: commands)
        
        let (output, error) = await runAppleScript(script)
        
        if !error.isEmpty {
            state = .error(message: error)
            lastError = "Failed to install port(s): \(error)"
            appendToConsole("Error installing ports: \(error)")
            Self.logger.error("Install failed: \(error)")
        } else {
            appendToConsole("Successfully installed \(portNames.count) port(s)")
            appendToConsole(output)
            state = .idle
        }
        
        // Refresh to detect partial success
        invalidateCache()
        await refreshInstalledPorts()
        let installedNames = Set(installedPorts.map { $0.name })
        let failedNames = portNames.filter { !installedNames.contains($0) }
        if !failedNames.isEmpty && error.isEmpty {
            let msg = "Partial install: \(failedNames.joined(separator: ", ")) may not have installed successfully."
            appendToConsole(msg)
            lastError = msg
            Self.logger.warning("\(msg)")
        }
    }
    
    func installPort(_ port: Port) async {
        await installPorts([port])
    }
    
    /// Uninstall multiple ports with a single password prompt
    func uninstallPorts(_ ports: [Port]) async {
        guard !ports.isEmpty else { return }
        guard !state.isLoading else {
            lastError = "Another operation is in progress. Please wait."
            Self.logger.warning("uninstallPorts blocked: another operation is in progress")
            return
        }
        
        let portNames = ports.map { $0.name }
        let invalidNames = portNames.filter { !Self.isValidPortName($0) }
        if !invalidNames.isEmpty {
            state = .error(message: "Invalid port name(s): \(invalidNames.joined(separator: ", "))")
            appendToConsole("Rejected uninstall — invalid port name(s): \(invalidNames.joined(separator: ", "))")
            return
        }
        
        state = .uninstalling(portName: portNames.joined(separator: ", "))
        appendToConsole("Uninstalling \(portNames.count) port(s): \(portNames.joined(separator: ", "))...")
        
        let commands = makeUninstallAndCacheCleanupCommand(portNames: portNames)
        let script = await makePrivilegedScript(for: commands)
        
        let (output, error) = await runAppleScript(script)
        
        if !error.isEmpty {
            state = .error(message: error)
            lastError = "Failed to uninstall port(s): \(error)"
            appendToConsole("Error uninstalling ports: \(error)")
            Self.logger.error("Uninstall failed: \(error)")
        } else {
            appendToConsole("Successfully uninstalled \(portNames.count) port(s)")
            appendToConsole(output)
            if didClearPortCache(output) {
                appendToConsole("Cleared cached files for uninstalled port(s)")
                state = .idle
            } else {
                let msg = "Ports were uninstalled, but clearing their cached files failed."
                state = .error(message: msg)
                lastError = msg
                appendToConsole(msg)
                Self.logger.error("\(msg)")
            }
        }
        
        // Refresh to detect partial success
        invalidateCache()
        await refreshInstalledPorts()
        
        let installedNames = Set(installedPorts.map { $0.name })
        let stillInstalled = portNames.filter { installedNames.contains($0) }
        if !stillInstalled.isEmpty && error.isEmpty {
            let msg = "Partial uninstall: \(stillInstalled.joined(separator: ", ")) may still be installed."
            appendToConsole(msg)
            lastError = msg
            Self.logger.warning("\(msg)")
        }
    }
    
    func uninstallPort(_ port: Port) async {
        await uninstallPorts([port])
    }
    
    /// Update multiple ports with a single password prompt
    @discardableResult
    func updatePorts(_ ports: [Port], automatically: Bool = false) async -> Bool {
        guard !ports.isEmpty else { return false }
        let passwordOverride: String?
        if automatically {
            let savedPassword = await Task.detached(priority: .utility) {
                try? Self.loadAdministratorPassword()
            }.value ?? nil
            guard let savedPassword else {
                appendToConsole("MacPorts 自动更新跳过：钥匙串中没有可读取的管理员凭据")
                return false
            }
            passwordOverride = savedPassword
        } else {
            passwordOverride = nil
        }
        guard !state.isLoading else {
            if automatically {
                appendToConsole("MacPorts 自动更新跳过：另一个操作正在运行")
            } else {
                lastError = "Another operation is in progress. Please wait."
            }
            Self.logger.warning("updatePorts blocked: another operation is in progress")
            return false
        }
        
        let portNames = ports.map { $0.name }
        let invalidNames = portNames.filter { !Self.isValidPortName($0) }
        if !invalidNames.isEmpty {
            if !automatically {
                state = .error(message: "Invalid port name(s): \(invalidNames.joined(separator: ", "))")
                lastError = "Invalid port name(s): \(invalidNames.joined(separator: ", "))"
            }
            appendToConsole("Rejected update — invalid port name(s): \(invalidNames.joined(separator: ", "))")
            return false
        }
        
        state = .updating(portName: portNames.joined(separator: ", "))
        appendToConsole("\(automatically ? "后台自动更新" : "Updating") \(portNames.count) port(s): \(portNames.joined(separator: ", "))...")
        
        let commands = privilegedCommands.command(action: "upgrade", portNames: portNames)
        let script = await makePrivilegedScript(for: commands, passwordOverride: passwordOverride)
        
        let (output, error) = await runAppleScript(script)
        
        let didUpdate = error.isEmpty
        var cleanupSucceeded = true
        if !didUpdate {
            state = automatically ? .idle : .error(message: error)
            if !automatically { lastError = "Failed to update port(s): \(error)" }
            appendToConsole("Error updating ports: \(error)")
            Self.logger.error("Update failed: \(error)")
        } else {
            appendToConsole("Successfully updated \(portNames.count) port(s)")
            appendToConsole(output)
            state = .idle
            if automatically {
                for name in portNames {
                    let cleanup = privilegedCommands.command(action: "clean --all", portNames: [name])
                    let cleanupScript = await makePrivilegedScript(for: cleanup, passwordOverride: passwordOverride)
                    let (_, cleanupError) = await runAppleScript(cleanupScript)
                    if cleanupError.isEmpty {
                        appendToConsole("MacPorts downloaded and build files removed for \(name)")
                    } else {
                        cleanupSucceeded = false
                        appendToConsole("MacPorts \(name) updated, but cache cleanup failed: \(cleanupError)")
                    }
                }
            }
        }
        
        invalidateCache()
        await refreshInstalledPorts()
        return didUpdate && cleanupSucceeded
    }
    
    @discardableResult
    func updatePort(_ port: Port, automatically: Bool = false) async -> Bool {
        await updatePorts([port], automatically: automatically)
    }
    
    func updateAllPorts() async {
        guard !state.isLoading else {
            lastError = "Another operation is in progress. Please wait."
            return
        }
        state = .updating(portName: "all outdated")
        appendToConsole("Updating all outdated ports...")
        
        let script = await makePrivilegedScript(for: "\(portCommand) upgrade outdated")
        
        let (output, error) = await runAppleScript(script)
        
        if !error.isEmpty {
            state = .error(message: error)
            lastError = "Failed to update all ports: \(error)"
            appendToConsole("Error updating ports: \(error)")
            Self.logger.error("Update all failed: \(error)")
        } else {
            appendToConsole("Successfully updated all ports")
            appendToConsole(output)
            state = .idle
        }
        
        invalidateCache()
        await refreshInstalledPorts()
    }
    
    // MARK: - Sync

    func reloadMacPortsSource() async -> String {
        await Task.detached(priority: .utility) {
            (try? Self.readMacPortsDefaultSource()) ?? ""
        }.value
    }

    func switchMacPortsSource(to source: String) async {
        guard !state.isLoading else {
            lastError = "Another operation is in progress. Please wait."
            return
        }
        guard isMacPortsInstalled else {
            state = .error(message: "MacPorts is not installed.")
            return
        }

        do {
            let sourceUpdate = try await Task.detached(priority: .utility) {
                let contents = try String(
                    contentsOfFile: "/opt/local/etc/macports/sources.conf",
                    encoding: .utf8
                )
                let updatedContents = try Self.replacingMacPortsDefaultSource(in: contents, with: source)
                return (
                    contents: contents,
                    updatedContents: updatedContents,
                    encodedContents: Data(updatedContents.utf8).base64EncodedString()
                )
            }.value
            guard sourceUpdate.updatedContents != sourceUpdate.contents else {
                return
            }

            state = .syncing
            appendToConsole("Switching MacPorts port source to \(source)...")

            let writeCommand = "/bin/echo '\(sourceUpdate.encodedContents)' | /usr/bin/base64 -D | /usr/bin/tee '/opt/local/etc/macports/sources.conf' > /dev/null"
            let script = await makePrivilegedScript(for: writeCommand)
            let (_, error) = await runAppleScript(script)
            guard error.isEmpty else {
                state = .error(message: error)
                lastError = "Failed to change MacPorts source: \(error)"
                appendToConsole("Error changing MacPorts source: \(error)")
                Self.logger.error("Changing MacPorts source failed: \(error)")
                return
            }

            appendToConsole("MacPorts source changed to \(source)")
            state = .idle
            await syncPortTree()
        } catch {
            state = .error(message: error.localizedDescription)
            lastError = "Failed to change MacPorts source: \(error.localizedDescription)"
            appendToConsole("Error changing MacPorts source: \(error.localizedDescription)")
            Self.logger.error("Changing MacPorts source failed: \(error.localizedDescription)")
        }
    }

    nonisolated private static func readMacPortsDefaultSource() throws -> String? {
        let contents = try String(contentsOfFile: "/opt/local/etc/macports/sources.conf", encoding: .utf8)
        return contents
            .components(separatedBy: .newlines)
            .first(where: { macPortsDefaultSource(in: $0) != nil })
            .flatMap(macPortsDefaultSource)
    }

    nonisolated private static func replacingMacPortsDefaultSource(in contents: String, with source: String) throws -> String {
        try validateMacPortsSource(source)

        let normalizedContents = contents
            .replacingOccurrences(of: "\r\n", with: "\n")
            .replacingOccurrences(of: "\r", with: "\n")
        let preservesTrailingNewline = normalizedContents.hasSuffix("\n")
        var lines = normalizedContents.components(separatedBy: "\n")
        if preservesTrailingNewline {
            lines.removeLast()
        }

        let defaultLineIndices = lines.indices.filter { macPortsDefaultSource(in: lines[$0]) != nil }
        if let firstDefaultLineIndex = defaultLineIndices.first {
            for index in defaultLineIndices {
                if index == firstDefaultLineIndex {
                    lines[index] = "\(source) [default]"
                } else {
                    let line = lines[index]
                    lines[index] = String(line.dropLast("[default]".count))
                        .trimmingCharacters(in: .whitespaces)
                }
            }
        } else {
            if let lastLine = lines.last, !lastLine.isEmpty {
                lines.append("")
            }
            lines.append("\(source) [default]")
        }

        let result = lines.joined(separator: "\n")
        return preservesTrailingNewline ? result + "\n" : result
    }

    nonisolated private static func macPortsDefaultSource(in line: String) -> String? {
        let trimmedLine = line.trimmingCharacters(in: .whitespaces)
        guard !trimmedLine.isEmpty,
              !trimmedLine.hasPrefix("#"),
              trimmedLine.hasSuffix("[default]") else {
            return nil
        }

        let source = String(trimmedLine.dropLast("[default]".count))
            .trimmingCharacters(in: .whitespaces)
        return source.isEmpty ? nil : source
    }

    nonisolated private static func validateMacPortsSource(_ source: String) throws {
        guard source == source.trimmingCharacters(in: .whitespacesAndNewlines),
              !source.isEmpty,
              !source.contains(where: \.isWhitespace),
              let components = URLComponents(string: source),
              let scheme = components.scheme?.lowercased(),
              ["rsync", "https", "http", "file"].contains(scheme),
              components.user == nil,
              components.password == nil,
              components.query == nil,
              components.fragment == nil,
              components.url != nil else {
            throw NSError(
                domain: "OSXUtility.MacPortsSource",
                code: 1,
                userInfo: [NSLocalizedDescriptionKey: "请输入有效的 rsync、HTTP、HTTPS 或 file 源地址。"]
            )
        }

        if scheme == "file" {
            guard components.path.hasPrefix("/"), components.host == nil || components.host?.isEmpty == true else {
                throw NSError(
                    domain: "OSXUtility.MacPortsSource",
                    code: 2,
                    userInfo: [NSLocalizedDescriptionKey: "本地源请使用绝对路径形式的 file URL。"]
                )
            }
        } else {
            guard let host = components.host, !host.isEmpty, !components.path.isEmpty else {
                throw NSError(
                    domain: "OSXUtility.MacPortsSource",
                    code: 3,
                    userInfo: [NSLocalizedDescriptionKey: "源地址必须包含服务器主机名和路径。"]
                )
            }
        }
    }
    
    func syncPortTree() async {
        guard !state.isLoading else {
            lastError = "Another operation is in progress. Please wait."
            return
        }
        state = .syncing
        appendToConsole("Syncing port tree...")
        
        let script = await makePrivilegedScript(for: "\(portCommand) selfupdate")
        
        let (output, error) = await runAppleScript(script)
        
        if !error.isEmpty {
            state = .error(message: error)
            lastError = "Failed to sync port tree: \(error)"
            appendToConsole("Error syncing: \(error)")
            Self.logger.error("Sync failed: \(error)")
        } else {
            appendToConsole("Successfully synced port tree")
            appendToConsole(output)
            state = .idle
        }
        
        invalidateCache()
        await checkForUpdates()
    }
    
    // MARK: - Port Info
    
    func getPortInfo(name: String) async -> String {
        guard Self.isValidPortName(name) else {
            appendToConsole("Rejected port info request — invalid port name: \(name)")
            return ""
        }
        
        // Check cache first
        if let cached = portInfoCache[name], cached.isValid(ttl: Self.cacheTTL) {
            return cached.value
        }
        
        let (output, error) = await runCommand([portCommand, "info", name])
        if !error.isEmpty {
            appendToConsole("Unable to read port info for '\(name)': \(error)")
            return ""
        }
        portInfoCache[name] = CacheEntry(value: output, timestamp: Date())
        return output
    }
    
    // MARK: - Helper Methods

    private func makePrivilegedScript(for command: String, passwordOverride: String? = nil) async -> String {
        let escapedCommand = Self.escapeAppleScriptString(command)
        let savedPassword: String?
        if passwordOverride == nil {
            savedPassword = await Task.detached(priority: .utility) {
                try? Self.loadAdministratorPassword()
            }.value ?? nil
        } else {
            savedPassword = nil
        }
        guard let password = passwordOverride ?? savedPassword else {
            return "do shell script \"\(escapedCommand)\" with administrator privileges"
        }

        let userName = Self.escapeAppleScriptString(NSUserName())
        let escapedPassword = Self.escapeAppleScriptString(password)
        return "do shell script \"\(escapedCommand)\" user name \"\(userName)\" password \"\(escapedPassword)\" with administrator privileges"
    }

    nonisolated private static func escapeAppleScriptString(_ value: String) -> String {
        value
            .replacingOccurrences(of: "\\", with: "\\\\")
            .replacingOccurrences(of: "\"", with: "\\\"")
            .replacingOccurrences(of: "\n", with: "\\n")
            .replacingOccurrences(of: "\r", with: "\\r")
    }

    private func runCommand(_ arguments: [String]) async -> (output: String, error: String) {
        return await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                let task = Process()
                let outputPipe = Pipe()
                let errorPipe = Pipe()
                
                task.executableURL = URL(fileURLWithPath: arguments[0])
                task.arguments = Array(arguments.dropFirst())
                task.standardOutput = outputPipe
                task.standardError = errorPipe
                
                do {
                    try task.run()
                    let readGroup = DispatchGroup()
                    var outputData = Data()
                    var errorData = Data()
                    readGroup.enter()
                    DispatchQueue.global(qos: .utility).async {
                        outputData = outputPipe.fileHandleForReading.readDataToEndOfFile()
                        readGroup.leave()
                    }
                    readGroup.enter()
                    DispatchQueue.global(qos: .utility).async {
                        errorData = errorPipe.fileHandleForReading.readDataToEndOfFile()
                        readGroup.leave()
                    }
                    task.waitUntilExit()
                    readGroup.wait()
                    
                    let output = String(data: outputData, encoding: .utf8) ?? ""
                    let error = String(data: errorData, encoding: .utf8) ?? ""
                    
                    continuation.resume(returning: (output, error))
                } catch {
                    continuation.resume(returning: ("", error.localizedDescription))
                }
            }
        }
    }

    private func runExternalCommand(executable: String, arguments: [String]) async -> (output: String, error: String, exitCode: Int32) {
        let outputLimit = Self.maxConsoleLength
        return await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                let logURL = FileManager.default.temporaryDirectory
                    .appendingPathComponent("OSXUtility-command-\(UUID().uuidString).log")
                let process = Process()
                process.executableURL = URL(fileURLWithPath: executable)
                process.arguments = arguments
                process.standardInput = FileHandle.nullDevice

                do {
                    guard FileManager.default.createFile(
                        atPath: logURL.path,
                        contents: Data(),
                        attributes: [.posixPermissions: 0o600]
                    ) else {
                        throw CocoaError(.fileWriteUnknown)
                    }
                    let logHandle = try FileHandle(forWritingTo: logURL)
                    process.standardOutput = logHandle
                    process.standardError = logHandle
                    try process.run()
                    process.waitUntilExit()
                    try? logHandle.close()

                    let data = (try? Data(contentsOf: logURL)) ?? Data()
                    try? FileManager.default.removeItem(at: logURL)
                    let output = String(data: data.suffix(outputLimit), encoding: .utf8) ?? ""
                    continuation.resume(returning: (output, "", process.terminationStatus))
                } catch {
                    try? FileManager.default.removeItem(at: logURL)
                    continuation.resume(returning: ("", error.localizedDescription, -1))
                }
            }
        }
    }
    
    private func runAppleScript(_ script: String) async -> (output: String, error: String) {
        return await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                var errorInfo: NSDictionary?
                let appleScript = NSAppleScript(source: script)
                let result = appleScript?.executeAndReturnError(&errorInfo)
                
                let output = result?.stringValue ?? ""
                let error = (errorInfo?[NSAppleScript.errorMessage] as? String) ?? ""
                
                continuation.resume(returning: (output, error))
            }
        }
    }
    
    private func appendToConsole(_ text: String) {
        let timestamp = DateFormatter.localizedString(from: Date(), dateStyle: .none, timeStyle: .medium)
        let line = "[\(timestamp)] \(text)\n"
        consoleLogBuffer += line
        scheduleConsoleFlush()
    }

    func appendConsoleLog(_ message: String) {
        guard !message.isEmpty else { return }
        appendToConsole(message)
    }

    func withOperationLog<T>(
        _ name: String,
        operation: () async throws -> T,
        failureMessage: (T) -> String? = { _ in nil }
    ) async rethrows -> T {
        let id = UUID()
        let startedAt = Date()
        loggedOperations.append((id, name))
        activeOperationNames = loggedOperations.map(\.name)
        appendToConsole("[操作] 开始：\(name)")
        defer {
            loggedOperations.removeAll { $0.id == id }
            activeOperationNames = loggedOperations.map(\.name)
        }

        do {
            let result = try await operation()
            let duration = String(format: "%.2f 秒", Date().timeIntervalSince(startedAt))
            if let message = failureMessage(result), !message.isEmpty {
                appendToConsole("[操作] 失败：\(name)（耗时 \(duration)）：\(message)")
            } else {
                appendToConsole("[操作] 完成：\(name)（耗时 \(duration)）")
            }
            return result
        } catch {
            let duration = String(format: "%.2f 秒", Date().timeIntervalSince(startedAt))
            appendToConsole("[操作] 失败：\(name)（耗时 \(duration)）：\(error.localizedDescription)")
            throw error
        }
    }

    private func scheduleConsoleFlush() {
        guard consoleFlushTask == nil else { return }
        consoleFlushTask = Task { [weak self] in
            do {
                try await Task.sleep(nanoseconds: Self.consoleFlushIntervalNanoseconds)
            } catch {
                return
            }
            guard let self else { return }
            self.flushConsoleBuffer()
            self.consoleFlushTask = nil
            if !self.consoleLogBuffer.isEmpty {
                self.scheduleConsoleFlush()
            }
        }
    }

    private func flushConsoleBuffer() {
        guard !consoleLogBuffer.isEmpty else { return }
        let flushedLines = consoleLogBuffer
        consoleLogBuffer = ""
        Task.detached(priority: .utility) {
            for line in flushedLines.split(whereSeparator: \.isNewline) {
                Self.logger.info("\(line)")
            }
        }

        var updatedOutput = consoleOutput + flushedLines
        if updatedOutput.count > Self.maxConsoleLength {
            let overflow = updatedOutput.count - Self.maxConsoleLength
            let start = updatedOutput.index(updatedOutput.startIndex, offsetBy: overflow)
            if let newlineIndex = updatedOutput[start...].firstIndex(of: "\n") {
                updatedOutput = String(updatedOutput[updatedOutput.index(after: newlineIndex)...])
            } else {
                updatedOutput = String(updatedOutput.suffix(Self.maxConsoleLength))
            }
        }
        consoleOutput = updatedOutput
    }

    func runPrivilegedCommand(_ command: String) async throws -> String {
        let script = await makePrivilegedScript(for: command)
        let (output, error) = await runAppleScript(script)
        guard error.isEmpty else {
            appendToConsole("Privileged command failed: \(error)")
            throw NSError(
                domain: "OSXUtility.PrivilegedCommand",
                code: 1,
                userInfo: [NSLocalizedDescriptionKey: error]
            )
        }

        appendToConsole(output)
        return output
    }

    func clearConsole() {
        consoleFlushTask?.cancel()
        consoleFlushTask = nil
        consoleLogBuffer = ""
        consoleOutput = ""
    }
}
