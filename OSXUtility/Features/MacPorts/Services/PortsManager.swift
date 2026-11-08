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
    @Published private(set) var installedHomebrewCaskTokens: Set<String> = []
    @Published private(set) var isInitializing = true
    @Published var isRefreshingApplications = false
    @Published private(set) var applicationUpdateResults: [String: [ApplicationUpdateResult]] = [:]
    @Published private(set) var isCheckingApplicationUpdates = false
    @Published private(set) var isUpgradingApplications = false
    @Published private(set) var applicationUpdateProgress: [String: Int] = [:]
    @Published private(set) var repositoryApplicationInstallProgress: [String: Int] = [:]
    @Published private(set) var repositoryApplicationsInstalling: Set<String> = []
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
    private let persistenceQueue = DispatchQueue(label: "com.yumore.OSXUtility.preferences", qos: .utility)
    private let applicationCatalog = ApplicationCatalog()
    private let applicationUpdateChecker = ApplicationUpdateChecker()
    private let applicationUpdateInstaller = ApplicationUpdateInstaller()
    private let applicationPackageInstaller = ApplicationPackageInstaller()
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
    static let missingMasInstallMessage = "mas is required for App Store installs, updates, and uninstalls. Install it with Homebrew (brew install mas) or MacPorts (sudo port install mas)."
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
    private var consoleLogBuffer: [String] = []
    private var consoleLogBufferHeadIndex = 0
    private var consoleLogBufferCharacterCount = 0
    private var consoleFlushTask: Task<Void, Never>?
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
        isMacPortsInstalled = false
        let portExecutable = portCommand
        let installQueueKey = Self.installQueueKey
        Task { [weak self] in
            guard let self else { return }
            let startupState = await Task.detached(priority: .utility) {
                (
                    FileManager.default.isExecutableFile(atPath: portExecutable),
                    UserDefaults.standard.stringArray(forKey: installQueueKey),
                    (try? Self.loadAdministratorPassword()) != nil
                )
            }.value
            self.isMacPortsInstalled = startupState.0
            if let names = startupState.1 {
                self.installQueue = names.map { Port(name: $0) }
            }
            self.hasSavedAdministratorPassword = startupState.2
            if self.isMacPortsInstalled {
                await self.fetchMacPortsVersion()
                await self.refreshInstalledPorts()
            }
            self.isInitializing = false
        }
    }
    
    private func persistInstallQueue() {
        let names = installQueue.map { $0.name }
        let key = Self.installQueueKey
        persistenceQueue.async {
            UserDefaults.standard.set(names, forKey: key)
        }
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
        guard !state.isLoading, !isUpgradingApplications else {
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

    /// Refreshes the installed-port inventory without running update checks or rescanning applications.
    func refreshInstalledPortsInventory() async {
        guard isMacPortsInstalled, !state.isLoading else { return }
        appendToConsole("Refreshing installed port inventory...")

        let (output, error) = await runCommand([portCommand, "installed"])
        guard error.isEmpty else {
            appendToConsole("Unable to refresh installed port inventory: \(error)")
            return
        }

        installedPorts = await Task.detached(priority: .utility) {
            output.components(separatedBy: "\n").compactMap(Self.parseInstalledPort)
        }.value
        appendToConsole("Found \(installedPorts.count) installed port record(s)")
    }
    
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
            async let scannedApplications = applicationCatalog.scan()
            async let homebrewCasks = HomebrewCaskCatalog.installedTokens()
            let (applications, caskTokens) = try await (scannedApplications, homebrewCasks)
            let currentUpdateResults = applicationUpdateResults
            let retainedUpdateResults = await Task.detached(priority: .utility) {
                let applicationPaths = Set(applications.map(\.path))
                return currentUpdateResults.filter { applicationPaths.contains($0.key) }
            }.value
            installedHomebrewCaskTokens = caskTokens
            installedApplications = applications
            applicationUpdateResults = retainedUpdateResults
            appendToConsole("Found \(installedApplications.count) applications in /Applications and ~/Applications")
        } catch {
            let message = "Unable to scan applications: \(error.localizedDescription)"
            lastError = message
            appendToConsole(message)
            Self.logger.error("\(message)")
        }
    }

    func isHomebrewCaskInstalled(_ token: String) -> Bool {
        installedHomebrewCaskTokens.contains(token)
    }

    func checkSoftwareUpdates() async {
        guard !isCheckingApplicationUpdates,
              !isInitializing,
              !isRefreshingApplications,
              !isUpgradingApplications,
              repositoryApplicationsInstalling.isEmpty,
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
    }

    func upgradeAvailableApplications(_ selectedApplications: [InstalledApplication]) async {
        guard !isUpgradingApplications,
              !isCheckingApplicationUpdates,
              !state.isLoading,
              repositoryApplicationsInstalling.isEmpty else {
            lastError = "Another update or package operation is already in progress."
            return
        }

        var seenOperations = Set<String>()
        var sparkleUpdates: [(InstalledApplication, ApplicationUpdateResult)] = []
        var homebrewTokens = Set<String>()
        var macPortsByName: [String: Port] = [:]
        var appStoreApplications: [String: InstalledApplication] = [:]

        let installedPaths = Set(installedApplications.map(\.path))
        for application in selectedApplications where installedPaths.contains(application.path) {
            guard let update = applicationUpdate(for: application) else { continue }
            let operationKey: String
            switch update.source {
            case .sparkle:
                operationKey = "sparkle:\(application.path)"
            case .homebrew:
                guard let token = update.caskToken else { continue }
                operationKey = "homebrew:\(token)"
            case .macPorts:
                guard let portName = application.portName else { continue }
                operationKey = "macports:\(portName)"
            case .appStore:
                guard let bundleIdentifier = application.bundleIdentifier else { continue }
                operationKey = "appstore:\(bundleIdentifier)"
            }
            guard seenOperations.insert(operationKey).inserted else { continue }

            switch update.source {
            case .sparkle:
                sparkleUpdates.append((application, update))
            case .homebrew:
                if let token = update.caskToken { homebrewTokens.insert(token) }
            case .macPorts:
                if let portName = application.portName,
                   let port = outdatedPorts.first(where: { $0.name == portName }) {
                    macPortsByName[portName] = port
                }
            case .appStore:
                if let bundleIdentifier = application.bundleIdentifier {
                    appStoreApplications[bundleIdentifier] = application
                }
            }
        }

        let manualSparkleUpdates = sparkleUpdates.filter {
            !applicationUpdateInstaller.canInstall(application: $0.0, update: $0.1)
        }
        let installableSparkleUpdates = sparkleUpdates.filter {
            applicationUpdateInstaller.canInstall(application: $0.0, update: $0.1)
        }
        lastError = nil
        if !manualSparkleUpdates.isEmpty {
            let appNames = manualSparkleUpdates.map { $0.0.name }.joined(separator: ", ")
            appendToConsole("[Applications] Sparkle updates require manual installation: \(appNames). Use Open on each application to visit its vendor update page.")
        }

        let totalOperations = installableSparkleUpdates.count + homebrewTokens.count + macPortsByName.count + appStoreApplications.count
        guard totalOperations > 0 else {
            appendToConsole(manualSparkleUpdates.isEmpty
                ? "No software updates are available to install."
                : "No automatically installable software updates are available.")
            return
        }

        isUpgradingApplications = true
        defer { isUpgradingApplications = false }
        appendToConsole("Starting manual upgrade for \(totalOperations) software package(s).")
        var succeeded = 0

        for (application, update) in installableSparkleUpdates {
            if await installSparkleUpdate(application, update: update) { succeeded += 1 }
        }
        for token in homebrewTokens.sorted() {
            if await updateHomebrewCask(token, checkForUpdatesAfter: false, duringBulkUpgrade: true) {
                succeeded += 1
            }
        }
        let macPorts = macPortsByName.values.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
        if !macPorts.isEmpty, await updatePorts(macPorts, duringBulkUpgrade: true) {
            succeeded += macPorts.count
        }
        for identifier in appStoreApplications.keys.sorted() {
            guard let application = appStoreApplications[identifier] else { continue }
            if await performAppStoreCommand(
                .update,
                applicationName: application.name,
                applicationIdentifier: identifier,
                refreshAfterCommand: false,
                duringBulkUpgrade: true
            ) {
                succeeded += 1
            }
        }

        isUpgradingApplications = false
        await checkSoftwareUpdates()
        if succeeded < totalOperations {
            lastError = ApplicationLanguage.localizedString("Some software updates failed. See the console for details.")
        }
        appendToConsole("Manual software upgrade completed: \(succeeded) of \(totalOperations) package(s) upgraded.")
    }

    @discardableResult
    func updateSparkleApplication(
        _ application: InstalledApplication,
        update: ApplicationUpdateResult,
        refreshAfterUpdate: Bool = true
    ) async -> Bool {
        guard update.source == .sparkle else { return false }
        guard !state.isLoading,
              !isCheckingApplicationUpdates,
              !isUpgradingApplications,
              repositoryApplicationsInstalling.isEmpty else {
            let message = "Another update or package operation is already in progress."
            lastError = message
            appendToConsole("[操作] 更新 \(application.name) 跳过：\(message)")
            return false
        }

        lastError = nil
        guard applicationUpdateInstaller.canInstall(application: application, update: update) else {
            await openSparkleUpdatePage(for: application, update: update)
            return false
        }
        let didInstall = await installSparkleUpdate(application, update: update)
        if didInstall && refreshAfterUpdate {
            await checkSoftwareUpdates()
        }
        return didInstall
    }

    func canInstallSparkleUpdate(
        _ application: InstalledApplication,
        update: ApplicationUpdateResult
    ) -> Bool {
        applicationUpdateInstaller.canInstall(application: application, update: update)
    }

    @discardableResult
    func openSparkleUpdatePage(
        for application: InstalledApplication,
        update: ApplicationUpdateResult
    ) async -> Bool {
        guard update.source == .sparkle,
              let updateURL = update.updateURL,
              updateURL.scheme?.lowercased() == "https",
              updateURL.host != nil else {
            appendToConsole("[Applications] \(application.name) has no valid HTTPS vendor update page.")
            return false
        }

        let didOpen = await SystemWorkspaceService.open(updateURL)
        if didOpen {
            appendToConsole("[Applications] Opened the HTTPS vendor update page for \(application.name).")
        } else {
            appendToConsole("[Applications] Could not open the vendor update page for \(application.name): \(updateURL.absoluteString)")
        }
        return didOpen
    }

    private func installSparkleUpdate(
        _ application: InstalledApplication,
        update: ApplicationUpdateResult
    ) async -> Bool {
        let path = application.path
        let applicationName = application.name
        guard applicationUpdateInstaller.canInstall(application: application, update: update) else {
            appendToConsole("[Applications] Skipped direct Sparkle installation for \(application.name); the update must be installed manually from its vendor page.")
            return false
        }
        if let bundleIdentifier = application.bundleIdentifier,
           !NSRunningApplication.runningApplications(withBundleIdentifier: bundleIdentifier).isEmpty {
            let message = "应用当前正在运行，无法安全替换。"
            lastError = message
            appendToConsole("[操作] 更新 \(application.name) 跳过：\(message)")
            return false
        }

        applicationUpdateProgress[path] = 0
        state = .updating(portName: application.name)
        defer {
            applicationUpdateProgress[path] = nil
            if case .updating = state { state = .idle }
        }

        do {
            try await withOperationLog("更新应用 \(application.name)", operation: {
                try await applicationUpdateInstaller.downloadAndInstall(
                    application: application,
                    update: update,
                    progress: { percentage in
                        Task { @MainActor [weak self] in
                            guard let self, self.applicationUpdateProgress[path] != nil else { return }
                            self.applicationUpdateProgress[path] = percentage
                            self.appendToConsole("[下载进度] \(applicationName)：\(percentage)%")
                        }
                    },
                    log: { [weak self] message in
                        Task { @MainActor in self?.appendToConsole(message) }
                    }
                )
            })
            return true
        } catch {
            lastError = error.localizedDescription
            Self.logger.error("Application update failed for \(application.name): \(error.localizedDescription)")
            return false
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
                return installedHomebrewCaskTokens.contains(token)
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
    func updateHomebrewCask(
        _ token: String,
        checkForUpdatesAfter: Bool = true,
        duringBulkUpgrade: Bool = false
    ) async -> Bool {
        guard !state.isLoading,
              (!isUpgradingApplications || duringBulkUpgrade) else {
            lastError = "Another operation is already in progress. Please wait."
            return false
        }
        if !installedHomebrewCaskTokens.contains(token) {
            installedHomebrewCaskTokens = await HomebrewCaskCatalog.installedTokens()
        }
        guard HomebrewCaskCatalog.isValidToken(token), installedHomebrewCaskTokens.contains(token) else {
            let message = "Could not verify an installed Homebrew Cask for this application."
            lastError = message
            return false
        }
        guard let brewCommand = await homebrewCommand(forInstalledCask: token) else {
            lastError = Self.missingHomebrewInstallMessage
            return false
        }

        state = .updating(portName: "Homebrew Cask \(token)")
        let operationName = "更新 Homebrew Cask \(token)"
        let startedAt = Date()
        appendToConsole("[操作] 开始：\(operationName)")
        appendToConsole("Updating Homebrew Cask \(token)...")
        let result = await runHomebrewCommand(
            executable: brewCommand,
            arguments: ["upgrade", "--cask", "--greedy", token],
            operationLabel: token
        )
        guard result.exitCode == 0 else {
            let message = homebrewFailureMessage(result)
            state = .error(message: message)
            lastError = "Failed to update Homebrew Cask \(token): \(message)"
            appendToConsole("[操作] 失败：\(operationName)（耗时 \(operationDuration(since: startedAt))）：\(message)")
            Self.logger.error("Homebrew Cask update failed for \(token): \(message)")
            return false
        }

        appendToConsole("Homebrew Cask \(token) updated")
        state = .idle
        appendToConsole("[操作] 完成：\(operationName)（耗时 \(operationDuration(since: startedAt))）")
        if checkForUpdatesAfter { await checkSoftwareUpdates() }
        return true
    }

    func installHomebrewCask(_ token: String) async {
        await performHomebrewCaskOperation(token, action: "install", state: .installing(portName: "Homebrew Cask \(token)"))
    }

    func installRepositoryApplication(_ repository: String) async {
        let resultID = "komi:\(repository)"
        guard !repositoryApplicationsInstalling.contains(resultID),
              !state.isLoading,
              !isCheckingApplicationUpdates,
              !isUpgradingApplications else {
            lastError = "Another application or package operation is already in progress."
            return
        }
        lastError = nil
        repositoryApplicationsInstalling.insert(resultID)
        repositoryApplicationInstallProgress[resultID] = 0
        state = .installing(portName: "Repo Store \(repository)")
        defer {
            repositoryApplicationsInstalling.remove(resultID)
            repositoryApplicationInstallProgress[resultID] = nil
            state = .idle
        }

        do {
            let cleanupWarning = try await withOperationLog("Install Repo Store application \(repository)") {
                try await self.applicationPackageInstaller.downloadAndInstall(
                    repository: repository,
                    privilegedCommand: { [weak self] command in
                        guard let self else { throw CancellationError() }
                        return try await self.runPrivilegedCommand(command)
                    },
                    progress: { [weak self] percentage in
                        Task { @MainActor [weak self] in
                            guard let self,
                                  self.repositoryApplicationsInstalling.contains(resultID) else { return }
                            self.repositoryApplicationInstallProgress[resultID] = percentage
                            if percentage == 100 || percentage.isMultiple(of: 5) {
                                self.appendConsoleLog("Repo Store \(repository)：下载进度 \(percentage)%")
                            }
                        }
                    },
                    log: { [weak self] message in
                        Task { @MainActor [weak self] in self?.appendConsoleLog(message) }
                    }
                )
            }
            await refreshApplications()
            if let cleanupWarning {
                lastError = cleanupWarning
            }
        } catch {
            lastError = error.localizedDescription
        }
    }

    @discardableResult
    func performAppStoreCommand(
        _ action: MasCommandService.Action,
        applicationName: String,
        applicationIdentifier: String,
        refreshAfterCommand: Bool = true,
        duringBulkUpgrade: Bool = false
    ) async -> Bool {
        guard !state.isLoading,
              !isCheckingApplicationUpdates,
              (!isUpgradingApplications || duringBulkUpgrade),
              repositoryApplicationsInstalling.isEmpty else {
            lastError = "Another application or package operation is already in progress."
            appendToConsole("[操作] App Store \(action.commandName) \(applicationName) 跳过：另一个操作正在运行")
            return false
        }

        lastError = nil
        let actionName = "App Store \(action.commandName) \(applicationName)"
        switch action {
        case .install:
            state = .installing(portName: applicationName)
        case .update:
            state = .updating(portName: applicationName)
        case .uninstall:
            state = .uninstalling(portName: applicationName)
        }
        defer { state = .idle }

        do {
            try await withOperationLog(actionName) {
                guard let executablePath = await MasCommandService.executablePath() else {
                    throw MasCommandService.CommandError.executableNotFound
                }
                let command = try MasCommandService.command(
                    executablePath: executablePath,
                    action: action,
                    applicationIdentifier: applicationIdentifier
                )
                self.appendToConsole("执行 mas 命令：\(command)")
                _ = try await self.runPrivilegedCommand(command)
            }
            if refreshAfterCommand { await refreshApplicationsAfterAppStoreCommand() }
            return true
        } catch {
            if let commandError = error as? MasCommandService.CommandError,
               case .executableNotFound = commandError {
                lastError = Self.missingMasInstallMessage
            } else {
                lastError = "\(actionName) failed: \(error.localizedDescription)"
            }
            return false
        }
    }

    private func refreshApplicationsAfterAppStoreCommand() async {
        await refreshApplications()
        isCheckingApplicationUpdates = true
        defer { isCheckingApplicationUpdates = false }
        applicationUpdateResults = await applicationUpdateChecker.check(
            applications: installedApplications,
            forceRefreshCatalog: true
        )
        applicationUpdatesCheckedAt = Date()
    }

    func uninstallHomebrewCask(_ token: String, zap: Bool = false) async {
        await performHomebrewCaskOperation(
            token,
            action: "uninstall",
            state: .uninstalling(portName: "Homebrew Cask \(token)"),
            zap: zap
        )
    }

    func uninstallHomebrewFormula(_ token: String) async {
        guard !state.isLoading, !isUpgradingApplications else {
            lastError = "Another operation is in progress. Please wait."
            return
        }
        guard HomebrewCaskCatalog.isValidToken(token) else {
            lastError = "The Homebrew Formula identifier is invalid."
            return
        }
        state = .uninstalling(portName: "Homebrew Formula \(token)")
        let operationName = "Homebrew Formula uninstall \(token)"
        let startedAt = Date()
        appendToConsole("[操作] 开始：\(operationName)")
        let brewCommand = await HomebrewCaskCatalog.preferredBrewCommand()
            ?? (FileManager.default.isExecutableFile(atPath: AnnexHomebrewManager.brewExecutable.path)
                ? AnnexHomebrewManager.brewExecutable.path
                : nil)
        guard let brewCommand else {
            let message = Self.missingHomebrewInstallMessage
            lastError = message
            state = .error(message: message)
            appendToConsole("[操作] 失败：\(operationName)（耗时 \(operationDuration(since: startedAt))）：\(message)")
            return
        }

        let result = await runHomebrewCommand(
            executable: brewCommand,
            arguments: ["uninstall", token],
            operationLabel: "Homebrew Formula \(token)"
        )
        guard result.exitCode == 0 else {
            let message = homebrewFailureMessage(result)
            lastError = "Failed to uninstall Homebrew Formula \(token): \(message)"
            state = .error(message: message)
            appendToConsole("[操作] 失败：\(operationName)（耗时 \(operationDuration(since: startedAt))）：\(message)")
            return
        }
        appendToConsole("Homebrew Formula \(token) uninstall completed")
        appendToConsole("[操作] 完成：\(operationName)（耗时 \(operationDuration(since: startedAt))）")
        state = .idle
        await refreshApplications()
    }

    private func homebrewCommand(forInstalledCask token: String? = nil, installIfMissing: Bool = false) async -> String? {
        if let token, let installedBrew = await HomebrewCaskCatalog.brewCommand(forInstalledCask: token) {
            return installedBrew
        }
        if let existingBrew = await HomebrewCaskCatalog.preferredBrewCommand() {
            return existingBrew
        }
        guard installIfMissing else { return nil }

        appendToConsole("未检测到 Homebrew；按需准备 OSXUtility 内置 Homebrew")
        do {
            return try await AnnexHomebrewManager.ensureAvailable { [weak self] line in
                Task { @MainActor [weak self] in self?.appendConsoleLog(line) }
            }
        } catch {
            lastError = "Unable to prepare Homebrew: \(error.localizedDescription)"
            appendToConsole("Homebrew 准备失败：\(error.localizedDescription)")
            return nil
        }
    }

    private func homebrewEnvironmentOverrides(for brewCommand: String) -> [String: String] {
        brewCommand == AnnexHomebrewManager.brewExecutable.path
            ? AnnexHomebrewManager.annexEnvironmentOverrides
            : [:]
    }

    private func runHomebrewCommand(
        executable: String,
        arguments: [String],
        operationLabel: String
    ) async -> (output: String, error: String, exitCode: Int32) {
        await HomebrewCommandRunner.run(
            executable: executable,
            arguments: arguments,
            operationLabel: operationLabel,
            environmentOverrides: homebrewEnvironmentOverrides(for: executable),
            onOutput: { [weak self] line in
                Task { @MainActor [weak self] in self?.appendConsoleLog(line) }
            }
        )
    }

    private func operationDuration(since start: Date) -> String {
        String(format: "%.2f 秒", Date().timeIntervalSince(start))
    }

    private func homebrewFailureMessage(_ result: (output: String, error: String, exitCode: Int32)) -> String {
        if !result.error.isEmpty { return result.error }
        if let lastOutputLine = result.output.split(whereSeparator: \.isNewline).last {
            return String(lastOutputLine)
        }
        return "Homebrew exited with code \(result.exitCode)."
    }

    private func performHomebrewCaskOperation(
        _ token: String,
        action: String,
        state operationState: PortOperationState,
        zap: Bool = false
    ) async {
        guard !state.isLoading, !isUpgradingApplications else {
            lastError = "Another operation is in progress. Please wait."
            return
        }
        guard HomebrewCaskCatalog.isValidToken(token) else {
            lastError = "The Homebrew Cask identifier is invalid."
            return
        }
        state = operationState
        let operationName = "Homebrew Cask \(action) \(token)"
        let startedAt = Date()
        appendToConsole("[操作] 开始：\(operationName)")
        appendToConsole("Homebrew Cask \(action): \(token)...")

        let brewCommand = await homebrewCommand(
            forInstalledCask: action == "uninstall" ? token : nil,
            installIfMissing: action == "install"
        )
        guard let brewCommand else {
            let message = action == "install" ? (lastError ?? Self.missingHomebrewInstallMessage) : Self.missingHomebrewInstallMessage
            state = .error(message: message)
            lastError = message
            appendToConsole("[操作] 失败：\(operationName)（耗时 \(operationDuration(since: startedAt))）：\(message)")
            return
        }

        var arguments = [action, "--cask"]
        if action == "uninstall", zap { arguments.append("--zap") }
        arguments.append(token)
        if action == "install" { arguments.append("--force") }
        let result = await runHomebrewCommand(
            executable: brewCommand,
            arguments: arguments,
            operationLabel: token
        )
        guard result.exitCode == 0 else {
            let message = homebrewFailureMessage(result)
            state = .error(message: message)
            lastError = "Failed to \(action) Homebrew Cask \(token): \(message)"
            appendToConsole("[操作] 失败：\(operationName)（耗时 \(operationDuration(since: startedAt))）：\(message)")
            return
        }

        appendToConsole("Homebrew Cask \(token) \(action) completed")
        appendToConsole("[操作] 完成：\(operationName)（耗时 \(operationDuration(since: startedAt))）")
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
        await applyUpdateStatus(toInstalledPorts: ports)
        state = .idle
        appendToConsole("Found \(ports.count) outdated ports")
    }

    /// Mirrors update availability onto installed ports so every view can show the same status.
    private func applyUpdateStatus(toInstalledPorts updates: [Port]) async {
        let installedPorts = installedPorts
        let updatedPorts = await Task.detached(priority: .utility) {
            let updatesByName = Dictionary(
                updates.map { ($0.name, $0) },
                uniquingKeysWith: { first, _ in first }
            )

            return installedPorts.map { installedPort in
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
        }.value
        self.installedPorts = updatedPorts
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
        guard !state.isLoading, !isUpgradingApplications else {
            lastError = "Another operation is in progress. Please wait."
            appendToConsole("[操作] 安装跳过：另一个操作正在运行")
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
        guard !state.isLoading, !isUpgradingApplications else {
            lastError = "Another operation is in progress. Please wait."
            appendToConsole("[操作] 卸载跳过：另一个操作正在运行")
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
    func updatePorts(_ ports: [Port], duringBulkUpgrade: Bool = false) async -> Bool {
        guard !ports.isEmpty else { return false }
        guard !state.isLoading,
              (!isUpgradingApplications || duringBulkUpgrade) else {
            lastError = "Another operation is already in progress. Please wait."
            appendToConsole("[操作] MacPorts 更新跳过：另一个操作正在运行")
            Self.logger.warning("updatePorts blocked: another operation is in progress")
            return false
        }
        
        let portNames = ports.map { $0.name }
        let invalidNames = portNames.filter { !Self.isValidPortName($0) }
        if !invalidNames.isEmpty {
            state = .error(message: "Invalid port name(s): \(invalidNames.joined(separator: ", "))")
            lastError = "Invalid port name(s): \(invalidNames.joined(separator: ", "))"
            appendToConsole("Rejected update — invalid port name(s): \(invalidNames.joined(separator: ", "))")
            return false
        }
        
        state = .updating(portName: portNames.joined(separator: ", "))
        appendToConsole("Updating \(portNames.count) port(s): \(portNames.joined(separator: ", "))...")
        
        let commands = privilegedCommands.command(action: "upgrade", portNames: portNames)
        let script = await makePrivilegedScript(for: commands)
        
        let (output, error) = await runAppleScript(script)
        
        let didUpdate = error.isEmpty
        if !didUpdate {
            state = .error(message: error)
            lastError = "Failed to update port(s): \(error)"
            appendToConsole("Error updating ports: \(error)")
            Self.logger.error("Update failed: \(error)")
        } else {
            appendToConsole("Successfully updated \(portNames.count) port(s)")
            appendToConsole(output)
            state = .idle
        }
        
        invalidateCache()
        await refreshInstalledPorts()
        return didUpdate
    }
    
    @discardableResult
    func updatePort(_ port: Port) async -> Bool {
        await updatePorts([port])
    }
    
    func updateAllPorts() async {
        guard !state.isLoading, !isUpgradingApplications else {
            lastError = "Another operation is in progress. Please wait."
            appendToConsole("[操作] 全量更新跳过：另一个操作正在运行")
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
        guard !state.isLoading, !isUpgradingApplications else {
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
        guard !state.isLoading, !isUpgradingApplications else {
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
        OperationLogFile.shared.append(line)
        let bufferedLine: String
        if line.count > Self.maxConsoleLength {
            bufferedLine = String(line.suffix(Self.maxConsoleLength))
        } else {
            bufferedLine = line
        }
        consoleLogBuffer.append(bufferedLine)
        consoleLogBufferCharacterCount += bufferedLine.count
        while consoleLogBufferCharacterCount > Self.maxConsoleLength,
              consoleLogBufferHeadIndex < consoleLogBuffer.count {
            consoleLogBufferCharacterCount -= consoleLogBuffer[consoleLogBufferHeadIndex].count
            consoleLogBufferHeadIndex += 1
        }
        if consoleLogBufferHeadIndex >= 512,
           consoleLogBufferHeadIndex * 2 >= consoleLogBuffer.count {
            consoleLogBuffer.removeFirst(consoleLogBufferHeadIndex)
            consoleLogBufferHeadIndex = 0
        }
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
        guard consoleLogBufferHeadIndex < consoleLogBuffer.count else { return }
        let flushedLines = consoleLogBuffer[consoleLogBufferHeadIndex...].joined()
        consoleLogBuffer.removeAll(keepingCapacity: true)
        consoleLogBufferHeadIndex = 0
        consoleLogBufferCharacterCount = 0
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
        OperationLogFile.shared.record("[操作] 用户清空应用内控制台")
        consoleFlushTask?.cancel()
        consoleFlushTask = nil
        consoleLogBuffer.removeAll(keepingCapacity: true)
        consoleLogBufferHeadIndex = 0
        consoleLogBufferCharacterCount = 0
        consoleOutput = ""
    }
}
