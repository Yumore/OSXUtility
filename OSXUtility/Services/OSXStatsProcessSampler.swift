import Foundation

struct OSXStatsProcessSampler {
    func topProcesses(limit: Int) -> [OSXStatsProcess] {
        let process = Process()
        let output = Pipe()
        process.executableURL = URL(fileURLWithPath: "/bin/ps")
        process.arguments = ["-A", "-o", "pid=", "-o", "rss=", "-o", "%cpu=", "-o", "comm="]
        process.standardOutput = output
        process.standardError = Pipe()

        do {
            try process.run()
            let data = output.fileHandleForReading.readDataToEndOfFile()
            process.waitUntilExit()
            guard process.terminationStatus == 0,
                  let text = String(data: data, encoding: .utf8) else { return [] }

            return text.components(separatedBy: .newlines)
                .compactMap(parseProcessLine)
                .sorted { $0.memoryBytes > $1.memoryBytes }
                .prefix(max(0, limit))
                .map { $0 }
        } catch {
            return []
        }
    }

    private func parseProcessLine(_ line: String) -> OSXStatsProcess? {
        let fields = line.split(maxSplits: 3, omittingEmptySubsequences: true, whereSeparator: \.isWhitespace)
        guard fields.count == 4,
              let pid = Int32(fields[0]),
              let memoryKilobytes = UInt64(fields[1]),
              let cpuPercent = Double(fields[2]) else { return nil }

        return OSXStatsProcess(
            pid: pid,
            name: String(fields[3]),
            memoryBytes: memoryKilobytes * 1_024,
            cpuPercent: cpuPercent
        )
    }
}
