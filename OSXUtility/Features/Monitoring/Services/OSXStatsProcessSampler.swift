import Foundation

struct OSXStatsProcessSampler {
    func allProcesses() -> [OSXStatsProcess] {
        let process = Process()
        let output = Pipe()
        process.executableURL = URL(fileURLWithPath: "/bin/ps")
        process.arguments = ["-A", "-o", "pid=", "-o", "rss=", "-o", "%cpu=", "-o", "user=", "-o", "etime=", "-o", "comm="]
        process.standardOutput = output
        process.standardError = Pipe()

        do {
            try process.run()
            let data = output.fileHandleForReading.readDataToEndOfFile()
            process.waitUntilExit()
            guard process.terminationStatus == 0,
                  let text = String(data: data, encoding: .utf8) else { return [] }

            return text.components(separatedBy: .newlines).compactMap(parseProcessLine)
        } catch {
            return []
        }
    }

    func topProcesses(limit: Int) -> [OSXStatsProcess] {
        allProcesses()
            .sorted { $0.memoryBytes > $1.memoryBytes }
            .prefix(max(0, limit))
            .map { $0 }
    }

    private func parseProcessLine(_ line: String) -> OSXStatsProcess? {
        let fields = line.split(maxSplits: 5, omittingEmptySubsequences: true, whereSeparator: \.isWhitespace)
        guard fields.count == 6,
              let pid = Int32(fields[0]),
              let memoryKilobytes = UInt64(fields[1]),
              let cpuPercent = Double(fields[2]),
              let elapsedSeconds = parseElapsedTime(String(fields[4])) else { return nil }

        return OSXStatsProcess(
            pid: pid,
            name: String(fields[5]),
            memoryBytes: memoryKilobytes * 1_024,
            cpuPercent: cpuPercent,
            user: String(fields[3]),
            elapsedSeconds: elapsedSeconds
        )
    }

    private func parseElapsedTime(_ value: String) -> Int? {
        let dayParts = value.split(separator: "-", maxSplits: 1).map(String.init)
        let days: Int
        let clock: String
        if dayParts.count == 2 {
            guard let parsedDays = Int(dayParts[0]) else { return nil }
            days = parsedDays
            clock = dayParts[1]
        } else {
            days = 0
            clock = value
        }
        let units = clock.split(separator: ":").compactMap { Int($0) }
        let clockSeconds: Int
        switch units.count {
        case 3: clockSeconds = units[0] * 3_600 + units[1] * 60 + units[2]
        case 2: clockSeconds = units[0] * 60 + units[1]
        case 1: clockSeconds = units[0]
        default: return nil
        }
        return days * 86_400 + clockSeconds
    }
}
