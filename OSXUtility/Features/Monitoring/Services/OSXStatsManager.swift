import Combine
import Foundation

@MainActor
final class OSXStatsManager: ObservableObject {
    @Published private(set) var topProcessesByMemory: [OSXStatsProcess] = []
    @Published private(set) var topProcessesByCPU: [OSXStatsProcess] = []
    @Published private(set) var isRefreshingProcesses = false
    @Published private(set) var isPurgingMemory = false
    @Published private(set) var statusMessage = "Ready"

    func refreshProcesses() async {
        guard !isRefreshingProcesses else { return }
        isRefreshingProcesses = true
        defer { isRefreshingProcesses = false }

        let topProcesses = await Task.detached(priority: .utility) {
            let processes = OSXStatsProcessSampler().allProcesses()
            return (
                byMemory: Array(processes.sorted { $0.memoryBytes > $1.memoryBytes }.prefix(10)),
                byCPU: Array(processes.sorted { $0.cpuPercent > $1.cpuPercent }.prefix(10))
            )
        }.value
        topProcessesByMemory = topProcesses.byMemory
        topProcessesByCPU = topProcesses.byCPU
    }

    func purgeMemory(using portsManager: PortsManager) async {
        guard !isPurgingMemory else { return }
        isPurgingMemory = true
        statusMessage = "Requesting administrator authorization…"
        defer { isPurgingMemory = false }

        do {
            _ = try await portsManager.runPrivilegedCommand("/usr/sbin/purge")
            statusMessage = "Memory purge completed. System caches may rebuild as apps run."
        } catch {
            statusMessage = "Memory purge failed: \(error.localizedDescription)"
        }
    }
}
