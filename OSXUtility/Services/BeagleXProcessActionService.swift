import Darwin
import Foundation

struct BeagleXProcessActionService {
    func terminate(pid: Int32) async throws {
        try await Task.detached(priority: .userInitiated) {
            try Self.terminateSynchronously(pid: pid)
        }.value
    }

    private static func terminateSynchronously(pid: Int32) throws {
        guard pid > 1 else {
            throw NSError(domain: "BeagleX.Process", code: 1, userInfo: [NSLocalizedDescriptionKey: "Protected system processes cannot be stopped here."])
        }
        let process = Process()
        let output = Pipe()
        process.executableURL = URL(fileURLWithPath: "/bin/ps")
        process.arguments = ["-o", "uid=", "-p", String(pid)]
        process.standardOutput = output
        process.standardError = Pipe()
        try process.run()
        let data = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        guard process.terminationStatus == 0,
              let ownerID = String(data: data, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines),
              let uid = UInt32(ownerID),
              uid == getuid() else {
            throw NSError(domain: "BeagleX.Process", code: 1, userInfo: [NSLocalizedDescriptionKey: "Only processes owned by the current user can be stopped here."])
        }
        guard kill(pid, SIGTERM) == 0 else {
            throw NSError(domain: NSPOSIXErrorDomain, code: Int(errno), userInfo: [NSLocalizedDescriptionKey: String(cString: strerror(errno))])
        }
    }
}
