import Foundation

actor OSXMotrixEngineService {
    private let portDefaultsKey = "osxMotrix.rpcPort"
    private let secretDefaultsKey = "osxMotrix.rpcSecret"
    private let sessionFileName = "aria2.session"
    private let requestTimeout: TimeInterval = 5
    private var process: Process?
    private var rpcPort = 0
    private var rpcSecret = ""

    func start(downloadDirectory: String) async throws -> Int32 {
        guard let executable = Self.findAria2Executable() else {
            throw EngineError.aria2NotInstalled
        }

        let appSupport = try Self.applicationSupportDirectory()
        try FileManager.default.createDirectory(
            at: appSupport,
            withIntermediateDirectories: true,
            attributes: [.posixPermissions: 0o700]
        )
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: appSupport.path)
        _ = try ensureDownloadDirectory(downloadDirectory)

        let defaults = UserDefaults.standard
        let savedPort = defaults.integer(forKey: portDefaultsKey)
        let savedSecret = defaults.string(forKey: secretDefaultsKey) ?? ""
        if savedPort > 0, !savedSecret.isEmpty {
            rpcPort = savedPort
            rpcSecret = savedSecret
            if (try? await call(method: "aria2.getVersion")) != nil {
                return 0
            }
        }

        let sessionURL = appSupport.appendingPathComponent(sessionFileName)
        if !FileManager.default.fileExists(atPath: sessionURL.path) {
            FileManager.default.createFile(atPath: sessionURL.path, contents: Data())
        }
        let configURL = appSupport.appendingPathComponent("aria2.conf")

        var lastLaunchError: Error?
        for attempt in 0..<8 {
            rpcPort = attempt == 0 && savedPort > 0 ? savedPort : Int.random(in: 20_000...60_000)
            rpcSecret = UUID().uuidString.replacingOccurrences(of: "-", with: "")
            defaults.set(rpcPort, forKey: portDefaultsKey)
            defaults.set(rpcSecret, forKey: secretDefaultsKey)

            let config = """
            enable-rpc=true
            rpc-listen-all=false
            rpc-listen-port=\(rpcPort)
            rpc-secret=\(rpcSecret)
            """
            try Data(config.utf8).write(to: configURL, options: .atomic)
            try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: configURL.path)

            let engineProcess = Process()
            engineProcess.executableURL = URL(fileURLWithPath: executable)
            engineProcess.arguments = [
                "--conf-path=\(configURL.path)",
                "--input-file=\(sessionURL.path)",
                "--save-session=\(sessionURL.path)",
                "--save-session-interval=10",
                "--auto-save-interval=10",
                "--continue=true",
                "--dir=\(downloadDirectory)",
                "--split=16",
                "--max-connection-per-server=16",
                "--max-concurrent-downloads=5",
                "--enable-dht=true",
                "--enable-dht6=true",
                "--bt-enable-lpd=true",
                "--console-log-level=warn",
                "--log-level=warn"
            ]
            engineProcess.standardOutput = FileHandle.nullDevice
            engineProcess.standardError = FileHandle.nullDevice

            do {
                try engineProcess.run()
            } catch {
                lastLaunchError = error
                continue
            }

            process = engineProcess
            for _ in 0..<24 {
                guard engineProcess.isRunning else { break }
                try? await Task.sleep(for: .milliseconds(250))
                if (try? await call(method: "aria2.getVersion")) != nil {
                    return engineProcess.processIdentifier
                }
            }

            if engineProcess.isRunning {
                engineProcess.terminate()
            }
            process = nil
            lastLaunchError = EngineError.engineDidNotRespond
        }

        throw EngineError.startFailed(lastLaunchError?.localizedDescription)
    }

    func fetchTasks() async throws -> [OSXMotrixDownloadTask] {
        let keys = [
            "gid", "status", "totalLength", "completedLength", "downloadSpeed", "uploadSpeed",
            "errorMessage", "dir", "files", "bittorrent"
        ]
        async let activeResult = call(method: "aria2.tellActive", params: [keys])
        async let waitingResult = call(method: "aria2.tellWaiting", params: [0, 100, keys])
        async let stoppedResult = call(method: "aria2.tellStopped", params: [0, 100, keys])
        let results = try await [activeResult, waitingResult, stoppedResult]

        var tasks: [OSXMotrixDownloadTask] = []
        var seen = Set<String>()
        for result in results {
            guard let items = result as? [[String: Any]] else {
                throw EngineError.invalidResponse
            }
            for item in items {
                let task = Self.makeTask(from: item)
                if !task.id.isEmpty, seen.insert(task.id).inserted {
                    tasks.append(task)
                }
            }
        }
        return tasks.sorted {
            let leftOrder = Self.statusOrder($0.status)
            let rightOrder = Self.statusOrder($1.status)
            if leftOrder != rightOrder { return leftOrder < rightOrder }
            return $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending
        }
    }

    func addURI(_ uri: String, destination: String) async throws -> String {
        _ = try ensureDownloadDirectory(destination)
        let options = [
            "dir": destination,
            "split": "16",
            "max-connection-per-server": "16"
        ]
        let result = try await call(method: "aria2.addUri", params: [[uri], options])
        guard let gid = result as? String else { throw EngineError.invalidResponse }
        return gid
    }

    func addTorrent(at url: URL, destination: String) async throws -> String {
        _ = try ensureDownloadDirectory(destination)
        let data = try await Task.detached(priority: .utility) {
            try Data(contentsOf: url, options: .mappedIfSafe)
        }.value
        guard !data.isEmpty, data.count <= 8 * 1024 * 1024 else {
            throw EngineError.invalidTorrentFile
        }
        let options = ["dir": destination]
        let result = try await call(method: "aria2.addTorrent", params: [data.base64EncodedString(), [], options])
        guard let gid = result as? String else { throw EngineError.invalidResponse }
        return gid
    }

    func pause(gid: String) async throws {
        _ = try await call(method: "aria2.pause", params: [gid])
    }

    func resume(gid: String) async throws {
        _ = try await call(method: "aria2.unpause", params: [gid])
    }

    func remove(gid: String, status: String) async throws {
        if status == "active" || status == "waiting" || status == "paused" {
            _ = try await call(method: "aria2.forceRemove", params: [gid])
            _ = try? await call(method: "aria2.removeDownloadResult", params: [gid])
        } else {
            _ = try await call(method: "aria2.removeDownloadResult", params: [gid])
        }
    }

    private func call(method: String, params: [Any] = []) async throws -> Any {
        guard rpcPort > 0, !rpcSecret.isEmpty,
              let url = URL(string: "http://127.0.0.1:\(rpcPort)/jsonrpc") else {
            throw EngineError.engineNotRunning
        }

        let requestID = UUID().uuidString
        let body: [String: Any] = [
            "jsonrpc": "2.0",
            "id": requestID,
            "method": method,
            "params": ["token:\(rpcSecret)"] + params
        ]
        let requestData = try JSONSerialization.data(withJSONObject: body)
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.timeoutInterval = requestTimeout
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = requestData

        let (data, response) = try await URLSession.shared.data(for: request)
        guard let httpResponse = response as? HTTPURLResponse,
              (200..<300).contains(httpResponse.statusCode),
              let object = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw EngineError.invalidResponse
        }
        if let rpcError = object["error"] as? [String: Any] {
            throw EngineError.rpcError(rpcError["message"] as? String ?? "aria2 returned an error.")
        }
        guard let result = object["result"] else { throw EngineError.invalidResponse }
        return result
    }

    private static func findAria2Executable() -> String? {
        let candidates = [
            "/opt/local/bin/aria2c",
            "/opt/homebrew/bin/aria2c",
            "/usr/local/bin/aria2c"
        ]
        return candidates.first(where: FileManager.default.isExecutableFile(atPath:))
    }

    private static func applicationSupportDirectory() throws -> URL {
        guard let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first else {
            throw EngineError.storageUnavailable
        }
        return support.appendingPathComponent("OSXUtility/OSXMotrix", isDirectory: true)
    }

    private func ensureDownloadDirectory(_ path: String) throws -> URL {
        let directory = URL(fileURLWithPath: path, isDirectory: true)
        do {
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        } catch {
            throw EngineError.downloadDirectoryUnavailable(path, error.localizedDescription)
        }
        var isDirectory: ObjCBool = false
        guard FileManager.default.fileExists(atPath: directory.path, isDirectory: &isDirectory),
              isDirectory.boolValue,
              FileManager.default.isWritableFile(atPath: directory.path) else {
            throw EngineError.downloadDirectoryUnavailable(path, nil)
        }
        return directory
    }

    private static func makeTask(from dictionary: [String: Any]) -> OSXMotrixDownloadTask {
        let files = dictionary["files"] as? [[String: Any]] ?? []
        let path = files.compactMap { $0["path"] as? String }.first(where: { !$0.isEmpty })
        let torrent = dictionary["bittorrent"] as? [String: Any]
        let torrentInfo = torrent?["info"] as? [String: Any]
        let fileName = path.map { URL(fileURLWithPath: $0).lastPathComponent }
        let name = fileName ?? (torrentInfo?["name"] as? String) ?? "Download"
        let uri = files
            .compactMap { $0["uris"] as? [[String: Any]] }
            .flatMap { $0 }
            .compactMap { $0["uri"] as? String }
            .first
        let source: String
        if let uri, let components = URLComponents(string: uri), let scheme = components.scheme?.lowercased() {
            if scheme == "magnet" {
                source = "BitTorrent magnet"
            } else if let host = components.host {
                source = "\(scheme.uppercased()) · \(host)"
            } else {
                source = scheme.uppercased()
            }
        } else if torrentInfo != nil {
            source = "BitTorrent"
        } else {
            source = ""
        }

        return OSXMotrixDownloadTask(
            id: dictionary["gid"] as? String ?? "",
            name: name,
            status: dictionary["status"] as? String ?? "unknown",
            totalLength: Int64(dictionary["totalLength"] as? String ?? "0") ?? 0,
            completedLength: Int64(dictionary["completedLength"] as? String ?? "0") ?? 0,
            downloadSpeed: Int64(dictionary["downloadSpeed"] as? String ?? "0") ?? 0,
            uploadSpeed: Int64(dictionary["uploadSpeed"] as? String ?? "0") ?? 0,
            directory: dictionary["dir"] as? String ?? path.map { URL(fileURLWithPath: $0).deletingLastPathComponent().path } ?? "",
            source: source,
            errorMessage: dictionary["errorMessage"] as? String
        )
    }

    private static func statusOrder(_ status: String) -> Int {
        switch status {
        case "active": return 0
        case "waiting": return 1
        case "paused": return 2
        case "error": return 3
        case "complete": return 4
        default: return 5
        }
    }

    enum EngineError: LocalizedError {
        case aria2NotInstalled
        case engineNotRunning
        case engineDidNotRespond
        case invalidResponse
        case invalidTorrentFile
        case storageUnavailable
        case downloadDirectoryUnavailable(String, String?)
        case rpcError(String)
        case startFailed(String?)

        var errorDescription: String? {
            switch self {
            case .aria2NotInstalled:
                return "aria2c is not installed. Install the aria2 package with MacPorts or Homebrew, then retry."
            case .engineNotRunning:
                return "The aria2 download engine is not running."
            case .engineDidNotRespond:
                return "aria2 started but its local RPC endpoint did not respond."
            case .invalidResponse:
                return "aria2 returned an invalid response."
            case .invalidTorrentFile:
                return "The torrent file is empty or larger than 8 MB."
            case .storageUnavailable:
                return "The OSXMotrix application support directory is unavailable."
            case .downloadDirectoryUnavailable(let path, let detail):
                return "The download folder is unavailable or not writable: \(path).\(detail.map { " \($0)" } ?? "")"
            case .rpcError(let message):
                return message
            case .startFailed(let detail):
                return "Could not start the aria2 download engine.\(detail.map { " \($0)" } ?? "")"
            }
        }
    }
}
