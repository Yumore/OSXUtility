import Combine
import Foundation

@MainActor
final class OSXStatsManager: ObservableObject {
    @Published private(set) var processes: [OSXStatsProcess] = []
    @Published private(set) var isRefreshingProcesses = false
    @Published private(set) var isPurgingMemory = false
    @Published private(set) var statusMessage = "Ready"

    func refreshProcesses() async {
        guard !isRefreshingProcesses else { return }
        isRefreshingProcesses = true
        defer { isRefreshingProcesses = false }

        processes = await Task.detached(priority: .utility) {
            OSXStatsProcessSampler().topProcesses(limit: 10)
        }.value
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
