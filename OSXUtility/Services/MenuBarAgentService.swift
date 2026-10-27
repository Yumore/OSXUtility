import Combine
import Foundation
import ServiceManagement

@MainActor
final class MenuBarAgentService: ObservableObject {
    @Published private(set) var status: SMAppService.Status = .notRegistered
    @Published private(set) var isChecking = true
    @Published private(set) var errorMessage: String?

    nonisolated private static let helperIdentifier = "com.yumore.OSXUtility.MenuBarAgent"
    private var checkedOnLaunch = false
    private var registerAfterChecking = false

    var isEnabled: Bool { status == .enabled }

    var statusDescription: String {
        switch status {
        case .enabled: "菜单栏监控服务已安装并启用。"
        case .requiresApproval: "服务已注册，请在系统设置的登录项中批准。"
        case .notRegistered: "菜单栏监控服务尚未注册。"
        case .notFound: "当前应用包中未找到菜单栏监控服务。"
        @unknown default: "无法读取菜单栏监控服务状态。"
        }
    }

    func checkOnLaunch(using portsManager: PortsManager, settings: MenuBarMonitoringSettings) async {
        guard !checkedOnLaunch else { return }
        checkedOnLaunch = true
        await refreshStatus(using: portsManager)
        if settings.isEnabled, status == .notRegistered {
            await register(using: portsManager)
        }
    }

    func refreshStatus(using portsManager: PortsManager) async {
        isChecking = true
        errorMessage = nil
        status = await portsManager.withOperationLog("检测菜单栏监控服务安装状态") {
            await Task.detached(priority: .utility) {
                SMAppService.loginItem(identifier: Self.helperIdentifier).status
            }.value
        }
        isChecking = false
        portsManager.appendConsoleLog("[菜单栏监控] \(statusDescription)")
        if registerAfterChecking {
            registerAfterChecking = false
            await registerIfNeeded(using: portsManager)
        }
    }

    func registerIfNeeded(using portsManager: PortsManager) async {
        guard status == .notRegistered else { return }
        if isChecking {
            registerAfterChecking = true
            return
        }
        await register(using: portsManager)
    }

    func register(using portsManager: PortsManager) async {
        guard !isChecking, status == .notRegistered else { return }
        isChecking = true
        errorMessage = nil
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
