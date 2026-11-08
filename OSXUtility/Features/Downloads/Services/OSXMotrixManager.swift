import AppKit
import Combine
import Darwin
import Foundation

@MainActor
final class OSXMotrixManager: ObservableObject {
    @Published private(set) var tasks: [OSXMotrixDownloadTask] = []
    @Published private(set) var isEngineRunning = false
    @Published private(set) var isStarting = false
    @Published private(set) var isRefreshing = false
    @Published private(set) var engineError: String?
    @Published private(set) var operationError: String?
    @Published private(set) var downloadDirectoryPath: String

    private let engine = OSXMotrixEngineService()
    private var pollingTask: Task<Void, Never>?
    private var engineProcessIdentifier: Int32?
    private var lastLoggedPollingError: String?
    private var lastKnownTaskStatuses: [String: String] = [:]
    private var terminationObserver: NSObjectProtocol?

    private static let downloadDirectoryDefaultsKey = "osxMotrix.downloadDirectory"

    init() {
        let defaultPath = FileManager.default.urls(for: .downloadsDirectory, in: .userDomainMask).first?.path
            ?? FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Downloads").path
        downloadDirectoryPath = UserDefaults.standard.string(forKey: Self.downloadDirectoryDefaultsKey) ?? defaultPath

        terminationObserver = NotificationCenter.default.addObserver(
            forName: NSApplication.willTerminateNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.terminateEngineForApplicationExit()
            }
        }
    }

    var totalDownloadSpeed: Int64 {
        tasks.reduce(0) { $0 + ($1.status == "active" ? $1.downloadSpeed : 0) }
    }

    var totalUploadSpeed: Int64 {
        tasks.reduce(0) { $0 + ($1.status == "active" ? $1.uploadSpeed : 0) }
    }

    func start(using portsManager: PortsManager) async {
        guard !isStarting else { return }
        if isEngineRunning {
            await refresh(using: portsManager)
            startPolling(using: portsManager)
            return
        }

        isStarting = true
        engineError = nil
        defer { isStarting = false }
        do {
            let pid = try await portsManager.withOperationLog("OSXMotrix start aria2 engine") {
                try await engine.start(downloadDirectory: downloadDirectoryPath)
            }
            engineProcessIdentifier = pid > 0 ? pid : nil
            isEngineRunning = true
            lastLoggedPollingError = nil
            startPolling(using: portsManager)
            await refresh(using: portsManager)
        } catch {
            engineError = error.localizedDescription
            isEngineRunning = false
        }
    }

    func addLink(_ input: String) async throws -> String {
        let uri = try Self.validatedURI(input)
        guard isEngineRunning else { throw OSXMotrixEngineService.EngineError.engineNotRunning }
        let gid = try await engine.addURI(uri, destination: downloadDirectoryPath)
        await refreshWithoutLogging()
        return gid
    }

    func addTorrent(at url: URL) async throws -> String {
        guard isEngineRunning else { throw OSXMotrixEngineService.EngineError.engineNotRunning }
        let gid = try await engine.addTorrent(at: url, destination: downloadDirectoryPath)
        await refreshWithoutLogging()
        return gid
    }

    func pause(_ task: OSXMotrixDownloadTask) async throws {
        try await engine.pause(gid: task.id)
        await refreshWithoutLogging()
    }

    func resume(_ task: OSXMotrixDownloadTask) async throws {
        try await engine.resume(gid: task.id)
        await refreshWithoutLogging()
    }

    func remove(_ task: OSXMotrixDownloadTask) async throws {
        try await engine.remove(gid: task.id, status: task.status)
        await refreshWithoutLogging()
    }

    func chooseDownloadDirectory(_ path: String) {
        downloadDirectoryPath = path
        UserDefaults.standard.set(path, forKey: Self.downloadDirectoryDefaultsKey)
    }

    func showOperationError(_ error: Error) {
        operationError = error.localizedDescription
    }

    func clearOperationError() {
        operationError = nil
    }

    func terminateEngineForApplicationExit() {
        pollingTask?.cancel()
        pollingTask = nil
        guard let engineProcessIdentifier else { return }
        _ = Darwin.kill(engineProcessIdentifier, SIGTERM)
        OperationLogFile.shared.record("[OSXMotrix] Sent SIGTERM to aria2 process \(engineProcessIdentifier) during app shutdown")
    }

    private func startPolling(using portsManager: PortsManager) {
        guard pollingTask == nil else { return }
        pollingTask = Task { @MainActor [weak self] in
            while !Task.isCancelled {
                do {
                    try await Task.sleep(for: .seconds(1))
                } catch {
                    return
                }
                guard let self else { return }
                await self.refresh(using: portsManager)
            }
        }
    }

    private func refresh(using portsManager: PortsManager) async {
        guard !isRefreshing else { return }
        isRefreshing = true
        defer { isRefreshing = false }
        do {
            let refreshedTasks = try await engine.fetchTasks()
            logTerminalTaskTransitions(refreshedTasks, using: portsManager)
            tasks = refreshedTasks
            isEngineRunning = true
            engineError = nil
            lastLoggedPollingError = nil
        } catch {
            isEngineRunning = false
            engineError = error.localizedDescription
            if lastLoggedPollingError != error.localizedDescription {
                portsManager.appendConsoleLog("[OSXMotrix] Download engine refresh failed: \(error.localizedDescription)")
                lastLoggedPollingError = error.localizedDescription
            }
        }
    }

    private func refreshWithoutLogging() async {
        do {
            tasks = try await engine.fetchTasks()
            isEngineRunning = true
            engineError = nil
        } catch {
            isEngineRunning = false
            engineError = error.localizedDescription
        }
    }

    private func logTerminalTaskTransitions(_ refreshedTasks: [OSXMotrixDownloadTask], using portsManager: PortsManager) {
        for task in refreshedTasks {
            guard let previousStatus = lastKnownTaskStatuses[task.id], previousStatus != task.status else { continue }
            switch task.status {
            case "complete":
                portsManager.appendConsoleLog("[OSXMotrix] Download completed: \(task.name) (gid \(task.id))")
            case "error":
                let detail = task.errorMessage.map { ": \($0)" } ?? ""
                portsManager.appendConsoleLog("[OSXMotrix] Download failed: \(task.name) (gid \(task.id))\(detail)")
            default:
                break
            }
        }
        lastKnownTaskStatuses = Dictionary(uniqueKeysWithValues: refreshedTasks.map { ($0.id, $0.status) })
    }

    private static func validatedURI(_ value: String) throws -> String {
        let uri = value.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !uri.isEmpty,
              !uri.contains(where: { $0.isWhitespace }),
              let components = URLComponents(string: uri),
              let scheme = components.scheme?.lowercased() else {
            throw OSXMotrixInputError.invalidURI
        }

        switch scheme {
        case "http", "https", "ftp":
            guard let host = components.host, !host.isEmpty else {
                throw OSXMotrixInputError.invalidURI
            }
        case "magnet":
            guard components.queryItems?.contains(where: { $0.name == "xt" && $0.value?.hasPrefix("urn:btih:") == true }) == true else {
                throw OSXMotrixInputError.invalidURI
            }
        default:
            throw OSXMotrixInputError.unsupportedScheme
        }
        return uri
    }

    private enum OSXMotrixInputError: LocalizedError {
        case invalidURI
        case unsupportedScheme

        var errorDescription: String? {
            switch self {
            case .invalidURI:
                return "Enter a valid HTTP, HTTPS, FTP, or BitTorrent magnet link."
            case .unsupportedScheme:
                return "OSXMotrix supports HTTP, HTTPS, FTP, magnet links, and .torrent files."
            }
        }
    }
}
