import Darwin
import Foundation

struct BeaglexNetworkScanner {
    func scan() -> [BeaglexFinding] {
        let processIDs = establishedProcessIDs()
        var visited = Set<pid_t>()
        var findings: [BeaglexFinding] = []

        for processID in processIDs where visited.insert(processID).inserted {
            guard let executable = executablePath(for: processID), isUserExecutable(executable) else { continue }
            guard !BeaglexCodeSignatureChecker.isSigned(at: executable) else { continue }

            findings.append(BeaglexFinding(
                category: .network,
                severity: .warning,
                title: "Unsigned process has an active TCP connection",
                detail: executable,
                path: executable
            ))
        }

        return findings
    }

    private func establishedProcessIDs() -> [pid_t] {
        let process = Process()
        let output = Pipe()
        process.executableURL = URL(fileURLWithPath: "/usr/sbin/lsof")
        process.arguments = ["-nP", "-iTCP", "-sTCP:ESTABLISHED", "-F", "p"]
        process.standardOutput = output
        process.standardError = Pipe()

        do {
            try process.run()
            let data = output.fileHandleForReading.readDataToEndOfFile()
            process.waitUntilExit()
            return String(data: data, encoding: .utf8)?
                .components(separatedBy: .newlines)
                .filter { $0.hasPrefix("p") }
                .compactMap { pid_t($0.dropFirst()) } ?? []
        } catch {
            return []
        }
    }

    private func executablePath(for processID: pid_t) -> String? {
        var buffer = [CChar](repeating: 0, count: Int(MAXPATHLEN))
        let length = proc_pidpath(processID, &buffer, UInt32(MAXPATHLEN))
        guard length > 0 else { return nil }
        return String(cString: buffer)
    }

    private func isUserExecutable(_ path: String) -> Bool {
        let systemPrefixes = ["/System/", "/usr/", "/sbin/", "/bin/"]
        return !systemPrefixes.contains(where: path.hasPrefix)
    }
}
