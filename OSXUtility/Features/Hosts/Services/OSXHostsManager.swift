import Combine
import Darwin
import Foundation

@MainActor
final class OSXHostsManager: ObservableObject {
    @Published private(set) var statusMessage = "Ready"
    @Published private(set) var errorMessage: String?
    @Published private(set) var hostsPreview = ""
    @Published private(set) var mappingCount = 0
    @Published private(set) var lastUpdatedAt: Date?
    @Published private(set) var isUpdating = false
    @Published private(set) var isRefreshingDNS = false

    static let sourceURL = URL(string: "https://hosts.gitcdn.top/hosts.txt")!
    nonisolated private static let blockStart = "# fetch-github-hosts begin"
    nonisolated private static let blockEnd = "# fetch-github-hosts end"
    nonisolated private static let maximumSourceSize = 1_000_000

    func updateHosts(using portsManager: PortsManager) async {
        guard !isUpdating, !isRefreshingDNS else { return }
        isUpdating = true
        errorMessage = nil
        statusMessage = "Downloading GitHub hosts…"
        appendLog("Fetching \(Self.sourceURL.absoluteString)", using: portsManager)
        defer { isUpdating = false }
        var hostsWereWritten = false

        do {
            let downloaded = try await downloadHosts()
            hostsPreview = downloaded.preview
            mappingCount = downloaded.mappingCount
            appendLog("Validated \(downloaded.mappingCount) GitHub host mappings", using: portsManager)

            let currentHosts = try await Task.detached(priority: .utility) {
                try String(contentsOfFile: "/etc/hosts", encoding: .utf8)
            }.value
            let updatedHosts = try await Task.detached(priority: .utility) {
                try Self.replacingManagedBlock(in: currentHosts, with: downloaded.block)
            }.value
            let encodedHosts = await Task.detached(priority: .utility) {
                Data(updatedHosts.utf8).base64EncodedString()
            }.value
            let writeCommand = "/usr/bin/printf '%s' '\(encodedHosts)' | /usr/bin/base64 -D | /usr/bin/tee /etc/hosts >/dev/null"

            statusMessage = "Writing /etc/hosts…"
            appendLog("Replacing only the managed GitHub hosts block", using: portsManager)
            _ = try await portsManager.runPrivilegedCommand(writeCommand)
            hostsWereWritten = true
            UserDefaults.standard.set(
                OSXHostsBlockFingerprint.make(for: downloaded.block),
                forKey: OSXHostsBlockFingerprint.userDefaultsKey
            )
            lastUpdatedAt = Date()
            appendLog("Updated /etc/hosts", using: portsManager)

            statusMessage = "Refreshing DNS cache…"
            try await refreshDNSCache(using: portsManager)
            statusMessage = "GitHub hosts updated and DNS cache refreshed."
            appendLog(statusMessage, using: portsManager)
        } catch {
            statusMessage = hostsWereWritten
                ? "Hosts updated, but DNS refresh failed."
                : "GitHub hosts update failed."
            errorMessage = error.localizedDescription
            appendLog("Error: \(error.localizedDescription)", using: portsManager)
        }
    }

    func refreshDNS(using portsManager: PortsManager) async {
        guard !isUpdating, !isRefreshingDNS else { return }
        isRefreshingDNS = true
        errorMessage = nil
        statusMessage = "Refreshing DNS cache…"
        appendLog("Flushing the macOS DNS cache", using: portsManager)
        defer { isRefreshingDNS = false }

        do {
            try await refreshDNSCache(using: portsManager)
            statusMessage = "DNS cache refreshed."
            appendLog(statusMessage, using: portsManager)
        } catch {
            statusMessage = "DNS cache refresh failed."
            errorMessage = error.localizedDescription
            appendLog("Error: \(error.localizedDescription)", using: portsManager)
        }
    }

    private func downloadHosts() async throws -> DownloadedHosts {
        var request = URLRequest(url: Self.sourceURL)
        request.timeoutInterval = 30
        let (data, response) = try await URLSession.shared.data(for: request)
        guard let httpResponse = response as? HTTPURLResponse,
              (200..<300).contains(httpResponse.statusCode) else {
            throw OSXHostsError.invalidResponse
        }
        guard data.count <= Self.maximumSourceSize else { throw OSXHostsError.sourceTooLarge }
        guard let contents = String(data: data, encoding: .utf8) else {
            throw OSXHostsError.invalidEncoding
        }

        return try await Task.detached(priority: .utility) {
            try Self.makeDownloadedHosts(from: contents)
        }.value
    }

    private func refreshDNSCache(using portsManager: PortsManager) async throws {
        let command = "/usr/bin/dscacheutil -flushcache && /usr/bin/killall -HUP mDNSResponder"
        _ = try await portsManager.runPrivilegedCommand(command)
    }

    nonisolated private static func makeDownloadedHosts(from contents: String) throws -> DownloadedHosts {
        let normalized = contents
            .replacingOccurrences(of: "\r\n", with: "\n")
            .replacingOccurrences(of: "\r", with: "\n")
        let lines = normalized.components(separatedBy: "\n")
        guard let begin = lines.firstIndex(of: "# fetch-github-hosts begin"),
              let end = lines.firstIndex(of: "# fetch-github-hosts end"),
              begin < end,
              lines[begin + 1..<end].contains(where: { isHostsEntry($0) }) else {
            throw OSXHostsError.invalidHostsData
        }

        let bodyLines = Array(lines[(begin + 1)..<end])
        let entryLines = bodyLines.filter(isHostsEntry)
        guard entryLines.allSatisfy(isValidHostsEntry) else {
            throw OSXHostsError.invalidHostsData
        }

        let body = bodyLines.joined(separator: "\n").trimmingCharacters(in: .newlines)
        let managedBlock = "\(blockStart)\n\(body)\n\(blockEnd)"
        let preview = entryLines.joined(separator: "\n")
        return DownloadedHosts(block: managedBlock, preview: preview, mappingCount: entryLines.count)
    }

    nonisolated private static func isHostsEntry(_ line: String) -> Bool {
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        return !trimmed.isEmpty && !trimmed.hasPrefix("#")
    }

    nonisolated private static func isValidHostsEntry(_ line: String) -> Bool {
        let entry = line.split(whereSeparator: { $0.isWhitespace })
        guard entry.count >= 2,
              isIPAddress(String(entry[0])) else { return false }

        return entry.dropFirst().allSatisfy { hostname in
            hostname.split(separator: ".", omittingEmptySubsequences: false).allSatisfy { label in
                guard !label.isEmpty,
                      label.first != "-",
                      label.last != "-" else { return false }
                return label.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-") }
            }
        }
    }

    nonisolated private static func isIPv4Address(_ value: String) -> Bool {
        let octets = value.split(separator: ".", omittingEmptySubsequences: false)
        guard octets.count == 4 else { return false }
        return octets.allSatisfy { octet in
            guard !octet.isEmpty,
                  octet.count <= 3,
                  octet.allSatisfy(\.isNumber),
                  let number = UInt8(octet) else { return false }
            return number.description == octet || octet == "0"
        }
    }

    nonisolated private static func isIPAddress(_ value: String) -> Bool {
        if isIPv4Address(value) { return true }
        var address = in6_addr()
        return value.withCString { inet_pton(AF_INET6, $0, &address) == 1 }
    }

    nonisolated private static func replacingManagedBlock(in hostsFile: String, with block: String) throws -> String {
        let normalized = hostsFile
            .replacingOccurrences(of: "\r\n", with: "\n")
            .replacingOccurrences(of: "\r", with: "\n")
        let hasTrailingNewline = normalized.hasSuffix("\n")
        var lines = normalized.components(separatedBy: "\n")
        if hasTrailingNewline { lines.removeLast() }

        let startIndices = lines.indices.filter { lines[$0] == blockStart }
        let endIndices = lines.indices.filter { lines[$0] == blockEnd }
        guard startIndices.count <= 1, endIndices.count <= 1,
              startIndices.isEmpty == endIndices.isEmpty else {
            throw OSXHostsError.incompleteManagedBlock
        }

        if let start = startIndices.first, let end = endIndices.first {
            guard start < end else { throw OSXHostsError.incompleteManagedBlock }
            lines.replaceSubrange(start...end, with: block.components(separatedBy: "\n"))
        } else {
            if !lines.isEmpty && !lines.last!.isEmpty {
                lines.append("")
            }
            lines.append(contentsOf: block.components(separatedBy: "\n"))
        }

        return lines.joined(separator: "\n") + (hasTrailingNewline || !lines.isEmpty ? "\n" : "")
    }

    private func appendLog(_ message: String, using portsManager: PortsManager) {
        portsManager.appendConsoleLog("[OSXHosts] \(message)")
    }
}

private struct DownloadedHosts: Sendable {
    let block: String
    let preview: String
    let mappingCount: Int
}

private enum OSXHostsError: LocalizedError {
    case invalidResponse
    case sourceTooLarge
    case invalidEncoding
    case invalidHostsData
    case incompleteManagedBlock

    var errorDescription: String? {
        switch self {
        case .invalidResponse:
            return "The hosts source did not return a successful HTTP response."
        case .sourceTooLarge:
            return "The downloaded hosts file is unexpectedly large; no changes were made."
        case .invalidEncoding:
            return "The hosts source response is not valid UTF-8 text."
        case .invalidHostsData:
            return "The downloaded hosts file has an unexpected format or contains invalid entries."
        case .incompleteManagedBlock:
            return "The GitHub hosts block in /etc/hosts is incomplete or duplicated; no changes were made."
        }
    }
}
