import Darwin
import Foundation

struct BeagleXProcessActionService {
    func canTerminate(pid: Int32) -> Bool {
        guard pid > 1 else { return false }
        let process = Process()
        let output = Pipe()
        process.executableURL = URL(fileURLWithPath: "/bin/ps")
        process.arguments = ["-o", "uid=", "-p", String(pid)]
        process.standardOutput = output
        process.standardError = Pipe()
        guard (try? process.run()) != nil else { return false }
        let data = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        guard process.terminationStatus == 0,
              let ownerID = String(data: data, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines),
              let uid = UInt32(ownerID) else { return false }
        return uid == getuid()
    }

    func terminate(pid: Int32) throws {
        guard canTerminate(pid: pid) else {
            throw NSError(domain: "BeagleX.Process", code: 1, userInfo: [NSLocalizedDescriptionKey: "Only processes owned by the current user can be stopped here."])
        }
        guard kill(pid, SIGTERM) == 0 else {
            throw NSError(domain: NSPOSIXErrorDomain, code: Int(errno), userInfo: [NSLocalizedDescriptionKey: String(cString: strerror(errno))])
        }
    }
}
