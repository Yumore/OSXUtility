import Combine
import Foundation
import ServiceManagement

@MainActor
final class MenuBarAgentService: ObservableObject {
    @Published private(set) var status: SMAppService.Status = .notRegistered
    @Published private(set) var isLocalAgentEnabled = false
    @Published private(set) var isChecking = true
    @Published private(set) var errorMessage: String?

    nonisolated private static let helperIdentifier = "com.yumore.OSXUtility.MenuBarAgent"
    private var checkedOnLaunch = false
    private var registerAfterChecking = false

    var isEnabled: Bool { status == .enabled || isLocalAgentEnabled }

    var statusDescription: String {
        if isLocalAgentEnabled { return "The menu bar monitor is running as a local login item." }
        return switch status {
        case .enabled: "The menu bar monitor is installed and enabled."
        case .requiresApproval: "The service is registered. Approve it in System Settings → Login Items."
        case .notRegistered: "The menu bar monitor is not registered."
        case .notFound: "macOS cannot find the app login item. Install the local menu bar service."
        @unknown default: "The menu bar monitor status is unavailable."
        }
    }

    func checkOnLaunch(using portsManager: PortsManager, settings: MenuBarMonitoringSettings) async {
        guard !checkedOnLaunch else { return }
        checkedOnLaunch = true
        await refreshStatus(using: portsManager)
        if settings.isEnabled, status == .notRegistered || status == .notFound {
            await register(using: portsManager)
        }
    }

    func refreshStatus(using portsManager: PortsManager) async {
        isChecking = true
        errorMessage = nil
        let result = await portsManager.withOperationLog("检测菜单栏监控服务安装状态") {
            await Task.detached(priority: .utility) {
                let status = SMAppService.loginItem(identifier: Self.helperIdentifier).status
                if status == .enabled {
                    try? LocalMenuBarAgentService.removeIfInstalled()
                }
                return (status, LocalMenuBarAgentService.isRunning())
            }.value
        }
        status = result.0
        isLocalAgentEnabled = result.1
        isChecking = false
        portsManager.appendConsoleLog("[菜单栏监控] \(statusDescription)")
        if registerAfterChecking {
            registerAfterChecking = false
            await registerIfNeeded(using: portsManager)
        }
    }

    func registerIfNeeded(using portsManager: PortsManager) async {
        guard status == .notRegistered || status == .notFound else { return }
        if isChecking {
            registerAfterChecking = true
            return
        }
        await register(using: portsManager)
    }

    func register(using portsManager: PortsManager) async {
        guard !isChecking, status == .notRegistered || status == .notFound else { return }
        isChecking = true
        errorMessage = nil
        if status == .notFound {
            let result = await portsManager.withOperationLog(
                "安装本地菜单栏监控服务",
                operation: {
                    await Task.detached(priority: .utility) {
                        do {
                            try LocalMenuBarAgentService.install()
                            return nil as String?
                        } catch {
                            return error.localizedDescription
                        }
                    }.value
                },
                failureMessage: { $0 }
            )
            errorMessage = result
            isLocalAgentEnabled = await Task.detached(priority: .utility) {
                LocalMenuBarAgentService.isRunning()
            }.value
            isChecking = false
            portsManager.appendConsoleLog("[菜单栏监控] \(statusDescription)")
            return
        }
        let result = await portsManager.withOperationLog(
            "注册菜单栏监控服务",
            operation: {
                await Task.detached(priority: .userInitiated) {
                    let service = SMAppService.loginItem(identifier: Self.helperIdentifier)
                    do {
                        try service.register()
                        return (service.status, nil as String?)
                    } catch {
                        return (service.status, error.localizedDescription)
                    }
                }.value
            },
            failureMessage: { $0.1 }
        )
        status = result.0
        errorMessage = result.1
        if status == .enabled {
            await Task.detached(priority: .utility) {
                try? LocalMenuBarAgentService.removeIfInstalled()
            }.value
            isLocalAgentEnabled = false
        }
        isChecking = false
        registerAfterChecking = false
        portsManager.appendConsoleLog("[菜单栏监控] \(statusDescription)")
    }

    func openApprovalSettings() {
        Task.detached(priority: .utility) {
            SMAppService.openSystemSettingsLoginItems()
        }
    }
}
