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
    @Published private(set) var applicationUpdatesCheckedAt: Date?
    @Published var state: PortOperationState = .idle
    @Published var consoleOutput: String = ""
    @Published var isMacPortsInstalled: Bool
    @Published var macPortsVersion: String = ""
    @Published private(set) var hasSavedAdministratorPassword = false
    
    /// Global install queue - ports marked for installation from any window
    @Published var installQueue: [Port] = [] {
        didSet { persistInstallQueue() }
    }
    
    /// Last error message for user-facing alert
    @Published var lastError: String?
    
    private let portCommand = "/opt/local/bin/port"
    private let applicationCatalog = ApplicationCatalog()
    private let applicationUpdateChecker = ApplicationUpdateChecker()
    private var privilegedCommands: PrivilegedPortCommandBuilder {
        PrivilegedPortCommandBuilder(portCommand: portCommand)
    }
    private static let logger = Logger(subsystem: Bundle.main.bundleIdentifier ?? "com.yumore.OSXUtility", category: "PortsManager")
    private static let installQueueKey = "persistedInstallQueue"
    private static let maxConsoleLength = 50_000
    private static let cacheCleanupSucceededMarker = "MACPORTS_UTILITY_CACHE_CLEANUP_SUCCEEDED"
    private static let cacheCleanupFailedMarker = "MACPORTS_UTILITY_CACHE_CLEANUP_FAILED"
    static let missingMacPortsInstallMessage = "MacPorts is required to install MacPorts ports, but it is not installed."
    static let missingHomebrewInstallMessage = "Homebrew is required to update this Cask, but it is not installed."
    private static let administratorPasswordService = Bundle.main.bundleIdentifier ?? "OSXUtility"
    
    // Cached regex for parsing
    private static let searchResultRegex = try! NSRegularExpression(pattern: #"^([a-zA-Z0-9._+\-]+)\s+@(\S+)\s+\(([^)]+)\)(?:\s+(.+))?$"#, options: [])
    private static let installedPortRegex = try! NSRegularExpression(pattern: #"^(\S+)\s+@(\S+)"#, options: [])
    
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
        // Check synchronously to avoid UI flash
        isMacPortsInstalled = FileManager.default.fileExists(atPath: portCommand)
        hasSavedAdministratorPassword = (try? Self.loadAdministratorPassword()) != nil
        
        // Restore persisted install queue
        if let names = UserDefaults.standard.stringArray(forKey: Self.installQueueKey) {
            installQueue = names.map { Port(name: $0) }
        }
        
        Task {
            if isMacPortsInstalled {
                await fetchMacPortsVersion()
                await refreshInstalledPorts()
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

        let script = makePrivilegedScript(for: "/usr/bin/id -u", passwordOverride: password)
        let (output, error) = await runAppleScript(script)
        guard error.isEmpty, output.trimmingCharacters(in: .whitespacesAndNewlines) == "0" else {
            throw Self.administratorPasswordError("密码验证失败，请确认密码正确且当前账户具有管理员权限。")
        }

        try Self.storeAdministratorPassword(password)
        hasSavedAdministratorPassword = true
    }

    func forgetAdministratorPassword() throws {
        try Self.deleteAdministratorPassword()
        hasSavedAdministratorPassword = false
    }

    private static func administratorPasswordQuery() -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: administratorPasswordService,
            kSecAttrAccount as String: NSUserName()
        ]
    }

    private static func loadAdministratorPassword() throws -> String? {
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

    private static func storeAdministratorPassword(_ password: String) throws {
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

    private static func deleteAdministratorPassword() throws {
        let status = SecItemDelete(administratorPasswordQuery() as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else {
            throw administratorPasswordError(for: status)
        }
    }

    private static func administratorPasswordError(for status: OSStatus) -> NSError {
        let message = SecCopyErrorMessageString(status, nil) as String?
            ?? "钥匙串操作失败（\(status)）。"
        return administratorPasswordError(message)
    }

    private static func administratorPasswordError(_ message: String) -> NSError {
        NSError(
            domain: "OSXUtility.AdministratorPassword",
            code: 1,
            userInfo: [NSLocalizedDescriptionKey: message]
        )
    }

    // MARK: - MacPorts Installation Check
    
    func checkMacPortsInstallation() async {
        let fileManager = FileManager.default
        isMacPortsInstalled = fileManager.fileExists(atPath: portCommand)
        
        if isMacPortsInstalled {
            await fetchMacPortsVersion()
        }
    }
    
    private func fetchMacPortsVersion() async {
        let (output, _) = await runCommand([portCommand, "version"])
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
            return enrichWithInstalledStatus(cached.value)
        }
        
        appendToConsole("Loading ports in category '\(category)'...")
        
        let (output, error) = await runCommand([portCommand, "search", "--category", "--glob", category])
        
        if !error.isEmpty && !error.contains("Warning") {
            appendToConsole("Error: \(error)")
            return []
        }
        
        var ports: [Port] = []
        let lines = output.components(separatedBy: "\n")
        
        for line in lines {
            if let port = parseSearchResult(line) {
                ports.append(port)
            }
        }
        
        // Cache raw results (without installed status, so it stays reusable)
        categoryCache[category] = CacheEntry(value: ports, timestamp: Date())
        
        let enriched = enrichWithInstalledStatus(ports)
        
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
            return enrichWithInstalledStatus(cached.value)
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
        
        var ports: [Port] = []
        let lines = output.components(separatedBy: "\n")
        
        for line in lines {
            if let port = parseSearchResult(line) {
                ports.append(port)
            }
        }
        
        // Cache raw results
        searchCache[cacheKey] = CacheEntry(value: ports, timestamp: Date())
        
        // Check which ones are installed
        let enriched = enrichWithInstalledStatus(ports)
        
        appendToConsole("Found \(enriched.count) ports matching '\(query)'")
        return enriched
    }
    
    /// Enrich ports with current installed status
    private func enrichWithInstalledStatus(_ ports: [Port]) -> [Port] {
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
    
    private func parseSearchResult(_ line: String) -> Port? {
        // Format: "portname @version (categories)"
        // Description on same or next line
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty else { return nil }
        
        // Match pattern: name @version (categories)
        // Name restricted to safe characters: alphanumeric, dot, hyphen, underscore, plus
        guard let match = Self.searchResultRegex.firstMatch(in: trimmed, options: [], range: NSRange(trimmed.startIndex..., in: trimmed)) else {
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
        
        let (output, _) = await runCommand([portCommand, "installed"])
        
        var ports: [Port] = []
        let lines = output.components(separatedBy: "\n")
        
        for line in lines {
            if let port = parseInstalledPort(line) {
                ports.append(port)
            }
        }
        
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
        guard !isCheckingApplicationUpdates, !isRefreshingApplications, !state.isLoading else { return }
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

    func updateHomebrewCask(_ token: String) async {
        guard !state.isLoading else {
            lastError = "Another operation is in progress. Please wait."
            return
        }
        guard HomebrewCaskCatalog.isValidToken(token), HomebrewCaskCatalog.isInstalled(token) else {
            lastError = "Could not verify an installed Homebrew Cask for this application."
            return
        }
        guard let brewCommand = ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
            .first(where: { FileManager.default.isExecutableFile(atPath: $0) }) else {
            lastError = Self.missingHomebrewInstallMessage
            return
        }

        state = .updating(portName: "Homebrew Cask \(token)")
        appendToConsole("Updating Homebrew Cask \(token)...")
        let (output, error, exitCode) = await runExternalCommand(
            executable: brewCommand,
            arguments: ["upgrade", "--cask", token]
        )
        guard exitCode == 0 else {
            let message = error.isEmpty ? output : error
            state = .error(message: message)
            lastError = "Failed to update Homebrew Cask \(token): \(message)"
            appendToConsole("Homebrew update failed: \(message)")
            return
        }

        appendToConsole(output)
        appendToConsole("Homebrew Cask \(token) updated")
        state = .idle
        await checkSoftwareUpdates()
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
    
    private func parseInstalledPort(_ line: String) -> Port? {
        // Format: "  portname @version_revision+variants (active)"
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty, !trimmed.hasPrefix("The following") else { return nil }
        
        guard let match = Self.installedPortRegex.firstMatch(in: trimmed, options: [], range: NSRange(trimmed.startIndex..., in: trimmed)) else {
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
        
        var ports: [Port] = []
        let lines = output.components(separatedBy: "\n")
        
        for line in lines {
            if let port = parseOutdatedPort(line) {
                ports.append(port)
            }
        }
        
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
    
    private func parseOutdatedPort(_ line: String) -> Port? {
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
        let script = makePrivilegedScript(for: commands)
        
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
        let script = makePrivilegedScript(for: commands)
        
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
    func updatePorts(_ ports: [Port]) async {
        guard !ports.isEmpty else { return }
        guard !state.isLoading else {
            lastError = "Another operation is in progress. Please wait."
            Self.logger.warning("updatePorts blocked: another operation is in progress")
            return
        }
        
        let portNames = ports.map { $0.name }
        let invalidNames = portNames.filter { !Self.isValidPortName($0) }
        if !invalidNames.isEmpty {
            state = .error(message: "Invalid port name(s): \(invalidNames.joined(separator: ", "))")
            appendToConsole("Rejected update — invalid port name(s): \(invalidNames.joined(separator: ", "))")
            return
        }
        
        state = .updating(portName: portNames.joined(separator: ", "))
        appendToConsole("Updating \(portNames.count) port(s): \(portNames.joined(separator: ", "))...")
        
        let commands = privilegedCommands.command(action: "upgrade", portNames: portNames)
        let script = makePrivilegedScript(for: commands)
        
        let (output, error) = await runAppleScript(script)
        
        if !error.isEmpty {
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
    }
    
    func updatePort(_ port: Port) async {
        await updatePorts([port])
    }
    
    func updateAllPorts() async {
        guard !state.isLoading else {
            lastError = "Another operation is in progress. Please wait."
            return
        }
        state = .updating(portName: "all outdated")
        appendToConsole("Updating all outdated ports...")
        
        let script = makePrivilegedScript(for: "\(portCommand) upgrade outdated")
        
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

    func reloadMacPortsSource() -> String {
        (try? Self.readMacPortsDefaultSource()) ?? ""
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
            try Self.validateMacPortsSource(source)
            let contents = try String(
                contentsOfFile: "/opt/local/etc/macports/sources.conf",
                encoding: .utf8
            )
            let updatedContents = try Self.replacingMacPortsDefaultSource(in: contents, with: source)
            guard updatedContents != contents else {
                return
            }

            state = .syncing
            appendToConsole("Switching MacPorts port source to \(source)...")

            let encodedContents = Data(updatedContents.utf8).base64EncodedString()
            let writeCommand = "/bin/echo '\(encodedContents)' | /usr/bin/base64 -D | /usr/bin/tee '/opt/local/etc/macports/sources.conf' > /dev/null"
            let (_, error) = await runAppleScript(makePrivilegedScript(for: writeCommand))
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

    private static func readMacPortsDefaultSource() throws -> String? {
        let contents = try String(contentsOfFile: "/opt/local/etc/macports/sources.conf", encoding: .utf8)
        return contents
            .components(separatedBy: .newlines)
            .first(where: { macPortsDefaultSource(in: $0) != nil })
            .flatMap(macPortsDefaultSource)
    }

    private static func replacingMacPortsDefaultSource(in contents: String, with source: String) throws -> String {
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

    private static func macPortsDefaultSource(in line: String) -> String? {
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

    private static func validateMacPortsSource(_ source: String) throws {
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
        
        let script = makePrivilegedScript(for: "\(portCommand) selfupdate")
        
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
        
        let (output, _) = await runCommand([portCommand, "info", name])
        portInfoCache[name] = CacheEntry(value: output, timestamp: Date())
        return output
    }
    
    // MARK: - Helper Methods

    private func makePrivilegedScript(for command: String, passwordOverride: String? = nil) -> String {
        let escapedCommand = Self.escapeAppleScriptString(command)
        guard let password = passwordOverride ?? (try? Self.loadAdministratorPassword()) else {
            return "do shell script \"\(escapedCommand)\" with administrator privileges"
        }

        let userName = Self.escapeAppleScriptString(NSUserName())
        let escapedPassword = Self.escapeAppleScriptString(password)
        return "do shell script \"\(escapedCommand)\" user name \"\(userName)\" password \"\(escapedPassword)\" with administrator privileges"
    }

    private static func escapeAppleScriptString(_ value: String) -> String {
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
                    task.waitUntilExit()
                    
                    let outputData = outputPipe.fileHandleForReading.readDataToEndOfFile()
                    let errorData = errorPipe.fileHandleForReading.readDataToEndOfFile()
                    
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
        consoleOutput += line
        Self.logger.info("\(text)")
        
        // Cap console output to prevent unbounded memory growth
        if consoleOutput.count > Self.maxConsoleLength {
            let overflow = consoleOutput.count - Self.maxConsoleLength
            if let newlineIndex = consoleOutput[consoleOutput.index(consoleOutput.startIndex, offsetBy: overflow)...].firstIndex(of: "\n") {
                consoleOutput = String(consoleOutput[consoleOutput.index(after: newlineIndex)...])
            } else {
                consoleOutput = String(consoleOutput.suffix(Self.maxConsoleLength))
            }
        }
    }

    func appendConsoleLog(_ message: String) {
        guard !message.isEmpty else { return }
        appendToConsole(message)
    }

    func runPrivilegedCommand(_ command: String) async throws -> String {
        let (output, error) = await runAppleScript(makePrivilegedScript(for: command))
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
        consoleOutput = ""
    }
}
