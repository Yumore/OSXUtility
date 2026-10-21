import Foundation

struct BeaglexPermissionScanner {
    private let sensitiveServices: [String: String] = [
        "kTCCServiceSystemPolicyAllFiles": "Full Disk Access",
        "kTCCServiceMicrophone": "Microphone",
        "kTCCServiceCamera": "Camera",
        "kTCCServiceScreenCapture": "Screen Recording",
        "kTCCServiceAccessibility": "Accessibility"
    ]

    func scan() -> [BeaglexFinding] {
        let databasePath = NSString(
            string: "~/Library/Application Support/com.apple.TCC/TCC.db"
        ).expandingTildeInPath
        guard FileManager.default.isReadableFile(atPath: databasePath) else {
            return [BeaglexFinding(
                category: .permission,
                severity: .info,
                title: "Permission database is not readable",
                detail: "Grant Full Disk Access to OSXUtility to inspect sensitive app permissions."
            )]
        }

        guard let rows = grantedServices(in: databasePath) else {
            return [BeaglexFinding(
                category: .permission,
                severity: .info,
                title: "Could not read permission records",
                detail: "macOS denied access to the TCC database or its schema is unsupported."
            )]
        }

        let servicesByBundle: [String: Set<String>] = Dictionary(grouping: rows) { $0.bundleIdentifier }
            .mapValues { Set($0.map { $0.service }) }

        return servicesByBundle.compactMap { bundleIdentifier, services in
            let sensitive = services.compactMap { sensitiveServices[$0] }.sorted()
            guard sensitive.count >= 2 else { return nil }
            let appPath = applicationPath(for: bundleIdentifier)
            guard let appPath, BeaglexCodeSignatureChecker.isSigned(at: appPath) else {
                return BeaglexFinding(
                    category: .permission,
                    severity: appPath == nil ? .info : .critical,
                    title: appPath == nil
                        ? "App with multiple sensitive permissions could not be verified"
                        : "Unsigned app holds multiple sensitive permissions",
                    detail: "\(bundleIdentifier): \(sensitive.joined(separator: ", "))",
                    path: appPath
                )
            }
            return nil
        }
    }

    private func grantedServices(in databasePath: String) -> [(bundleIdentifier: String, service: String)]? {
        guard let columnsOutput = runSQLite(databasePath: databasePath, query: "PRAGMA table_info(access);") else {
            return nil
        }
        let columns = Set(columnsOutput.components(separatedBy: .newlines).compactMap { line -> String? in
            let parts = line.components(separatedBy: "|")
            return parts.count > 1 ? parts[1] : nil
        })

        let grantedExpression: String
        if columns.contains("auth_value") {
            grantedExpression = "auth_value = 2"
        } else if columns.contains("allowed") {
            grantedExpression = "allowed = 1"
        } else {
            return nil
        }
        guard columns.contains("client"), columns.contains("service"), columns.contains("client_type") else {
            return nil
        }

        let query = "SELECT client, service FROM access WHERE (\(grantedExpression)) AND client_type = 0;"
        guard let output = runSQLite(databasePath: databasePath, query: query) else { return nil }
        return output.components(separatedBy: .newlines).compactMap { line in
            let parts = line.components(separatedBy: "|")
            guard parts.count == 2 else { return nil }
            return (parts[0], parts[1])
        }
    }

    private func runSQLite(databasePath: String, query: String) -> String? {
        let process = Process()
        let output = Pipe()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/sqlite3")
        process.arguments = ["-separator", "|", databasePath, query]
        process.standardOutput = output
        process.standardError = Pipe()

        do {
            try process.run()
            let data = output.fileHandleForReading.readDataToEndOfFile()
            process.waitUntilExit()
            guard process.terminationStatus == 0 else { return nil }
            return String(data: data, encoding: .utf8)
        } catch {
            return nil
        }
    }

    private func applicationPath(for bundleIdentifier: String) -> String? {
        guard bundleIdentifier.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "." || $0 == "-") }) else {
            return nil
        }
        let query = "kMDItemCFBundleIdentifier == '\(bundleIdentifier)'"
        let process = Process()
        let output = Pipe()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/mdfind")
        process.arguments = [query]
        process.standardOutput = output
        process.standardError = Pipe()

        do {
            try process.run()
            let data = output.fileHandleForReading.readDataToEndOfFile()
            process.waitUntilExit()
            return String(data: data, encoding: .utf8)?
                .components(separatedBy: .newlines)
                .first { $0.hasSuffix(".app") }
        } catch {
            return nil
        }
    }
}
