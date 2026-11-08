import Darwin
import Foundation

struct BeagleXProcessVisibilityScanner {
    private static let snapshotCount = 3

    func scan() async -> [BeaglexFinding] {
        await Task.detached(priority: .utility) {
            Self.scanSnapshots()
        }.value
    }

    private static func scanSnapshots() -> [BeaglexFinding] {
        var libprocOnly: [pid_t: Int] = [:]
        var sysctlOnly: [pid_t: Int] = [:]

        for snapshotIndex in 0..<snapshotCount {
            guard let libprocPIDs = processIDsFromLibproc(),
                  let sysctlPIDs = processIDsFromSysctl() else {
                return [BeaglexFinding(
                    category: .hiddenProcess,
                    severity: .info,
                    title: "Hidden-process cross-check unavailable",
                    detail: "macOS did not return both process lists, so this scan could not compare the two process-enumeration APIs."
                )]
            }

            for processID in libprocPIDs.subtracting(sysctlPIDs) {
                libprocOnly[processID, default: 0] += 1
            }
            for processID in sysctlPIDs.subtracting(libprocPIDs) {
                sysctlOnly[processID, default: 0] += 1
            }

            if snapshotIndex < snapshotCount - 1 {
                Thread.sleep(forTimeInterval: 0.15)
            }
        }

        let persistentMismatches = libprocOnly.compactMap { processID, count -> BeaglexFinding? in
            guard count == snapshotCount else { return nil }
            let executable = processPath(for: processID)
            return BeaglexFinding(
                category: .hiddenProcess,
                severity: .warning,
                title: "Process list mismatch for PID \(processID)",
                detail: "proc_listallpids reported this PID while KERN_PROC_ALL did not in all three snapshots. Executable: \(executable ?? "unavailable"). Process start or exit races can produce temporary mismatches, so verify this signal with another scanner.",
                path: executable
            )
        } + sysctlOnly.compactMap { processID, count -> BeaglexFinding? in
            guard count == snapshotCount else { return nil }
            let executable = processPath(for: processID)
            return BeaglexFinding(
                category: .hiddenProcess,
                severity: .warning,
                title: "Process list mismatch for PID \(processID)",
                detail: "KERN_PROC_ALL reported this PID while proc_listallpids did not in all three snapshots. Executable: \(executable ?? "unavailable"). Process start or exit races can produce temporary mismatches, so verify this signal with another scanner.",
                path: executable
            )
        }

        return persistentMismatches.sorted { $0.title < $1.title }
    }

    private static func processPath(for processID: pid_t) -> String? {
        var buffer = [CChar](repeating: 0, count: Int(MAXPATHLEN))
        let length = proc_pidpath(processID, &buffer, UInt32(MAXPATHLEN))
        guard length > 0 else { return nil }
        return String(cString: buffer)
    }

    private static func processIDsFromLibproc() -> Set<pid_t>? {
        let initialCount = proc_listallpids(nil, 0)
        guard initialCount > 0 else { return nil }
        var capacity = max(Int(initialCount) + 32, 64)

        for _ in 0..<3 {
            var processIDs = [pid_t](repeating: 0, count: capacity)
            let count = processIDs.withUnsafeMutableBytes { buffer in
                proc_listallpids(buffer.baseAddress, Int32(buffer.count))
            }
            guard count >= 0 else { return nil }
            if Int(count) < capacity {
                return Set(processIDs.prefix(Int(count)).filter { $0 > 1 })
            }
            capacity = Int(count) + 32
        }

        return nil
    }

    private static func processIDsFromSysctl() -> Set<pid_t>? {
        var mib: [Int32] = [CTL_KERN, KERN_PROC, KERN_PROC_ALL, 0]
        var requiredLength = 0
        let sizeResult = mib.withUnsafeMutableBufferPointer { mibBuffer in
            sysctl(mibBuffer.baseAddress, u_int(mibBuffer.count), nil, &requiredLength, nil, 0)
        }
        guard sizeResult == 0, requiredLength > 0 else { return nil }

        let recordSize = MemoryLayout<kinfo_proc>.stride
        let byteCount = requiredLength + (recordSize * 32)
        let buffer = UnsafeMutableRawPointer.allocate(
            byteCount: byteCount,
            alignment: MemoryLayout<kinfo_proc>.alignment
        )
        defer { buffer.deallocate() }

        var resultLength = byteCount
        let result = mib.withUnsafeMutableBufferPointer { mibBuffer in
            sysctl(mibBuffer.baseAddress, u_int(mibBuffer.count), buffer, &resultLength, nil, 0)
        }
        guard result == 0 else { return nil }

        let recordCount = resultLength / recordSize
        let records = buffer.bindMemory(to: kinfo_proc.self, capacity: recordCount)
        return Set((0..<recordCount).map { records[$0].kp_proc.p_pid }.filter { $0 > 1 })
    }
}
