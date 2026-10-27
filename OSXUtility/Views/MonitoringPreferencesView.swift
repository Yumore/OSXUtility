import ServiceManagement
import SwiftUI

struct MonitoringPreferencesView: View {
    private enum MacPortsSourcePreset: String, CaseIterable {
        case official
        case tsinghua
        case custom

        var title: String {
            switch self {
            case .official: "MacPorts 官方源"
            case .tsinghua: "清华大学镜像"
            case .custom: "自定义源"
            }
        }

        var sourceURL: String? {
            switch self {
            case .official: "rsync://rsync.macports.org/macports/release/tarballs/ports.tar"
            case .tsinghua: "rsync://mirrors.tuna.tsinghua.edu.cn/macports/release/tarballs/ports.tar"
            case .custom: nil
            }
        }
    }

    private enum AppStoreRegion: String, CaseIterable, Identifiable {
        case unitedStates = "us"
        case mainlandChina = "cn"
        case taiwan = "tw"
        case japan = "jp"
        case unitedKingdom = "gb"
        case canada = "ca"
        case australia = "au"

        var id: String { rawValue }

        var title: String {
            switch self {
            case .unitedStates: return "美国"
            case .mainlandChina: return "中国大陆"
            case .taiwan: return "中国台湾"
            case .japan: return "日本"
            case .unitedKingdom: return "英国"
            case .canada: return "加拿大"
            case .australia: return "澳大利亚"
            }
        }
    }

    @ObservedObject var settings: MenuBarMonitoringSettings
    @ObservedObject var portsManager: PortsManager
    @ObservedObject var automationManager: BeagleXAutomationManager
    @ObservedObject var desktopOverlayManager: BeagleXDesktopOverlayManager
    @ObservedObject var securityScheduler: BeagleXSecurityScheduler
    @ObservedObject var menuBarAgentService: MenuBarAgentService
    var onMonitoringEnabledChanged: (Bool) -> Void = { _ in }
    @AppStorage("appearanceMode") private var appearanceMode: AppearanceMode = .system
    @AppStorage("applicationUpdateStoreRegion") private var applicationUpdateStoreRegion = AppStoreRegion.unitedStates.rawValue
    @State private var administratorPassword = ""
    @State private var isSavingPassword = false
    @State private var passwordStatus: String?
    @State private var passwordStatusIsError = false
    @State private var selectedMacPortsSourcePreset: MacPortsSourcePreset = .official
    @State private var customMacPortsSource = ""
    @State private var currentMacPortsSource = ""
    @State private var isApplyingMacPortsSource = false
    @State private var macPortsSourceStatus: String?
    @State private var macPortsSourceStatusIsError = false
    @State private var startsAtLogin = false
    @State private var isUpdatingLoginItem = false
    @State private var loginItemServiceStatus: SMAppService.Status = .notRegistered
    @State private var loginItemMessage: String?

    var body: some View {
        Form {
            Section("外观") {
                Picker("主题", selection: $appearanceMode) {
                    ForEach(AppearanceMode.allCases, id: \.self) { mode in
                        Text(mode.title).tag(mode)
                    }
                }
                .pickerStyle(.segmented)
            }

            Section("管理员密码") {
                if portsManager.hasSavedAdministratorPassword {
                    Label("已记住管理员密码", systemImage: "key.fill")
                        .foregroundStyle(.secondary)
                }

                SecureField("输入管理员密码", text: $administratorPassword)
                    .textContentType(.password)

                HStack {
                    Button(portsManager.hasSavedAdministratorPassword ? "更新密码" : "记住密码") {
                        saveAdministratorPassword()
                    }
                    .disabled(administratorPassword.isEmpty || isSavingPassword)

                    if portsManager.hasSavedAdministratorPassword {
                        Button("忘记密码", role: .destructive) {
                            forgetAdministratorPassword()
                        }
                        .disabled(isSavingPassword)
                    }

                    if isSavingPassword {
                        ProgressView()
                            .controlSize(.small)
                    }
                }

                Text("密码会安全保存在 macOS 钥匙串，并用于 MacPorts 安装、卸载、升级和同步。")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)

                if let passwordStatus {
                    Text(passwordStatus)
                        .font(.caption)
                        .foregroundStyle(passwordStatusIsError ? Color.red : Color.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }

            Section("MacPorts 源管理") {
                Picker("端口源", selection: $selectedMacPortsSourcePreset) {
                    ForEach(MacPortsSourcePreset.allCases, id: \.self) { preset in
                        Text(preset.title).tag(preset)
                    }
                }

                if selectedMacPortsSourcePreset == .custom {
                    TextField("rsync://、https:// 或 file:// 地址", text: $customMacPortsSource)
                        .textFieldStyle(.roundedBorder)
                }

                HStack(alignment: .top) {
                    Text("当前默认源")
                    Spacer(minLength: 12)
                    Text(currentMacPortsSource.isEmpty
                         ? "无法读取 sources.conf"
                         : currentMacPortsSource)
                        .font(.caption.monospaced())
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.trailing)
                        .textSelection(.enabled)
                }

                Text("切换后会更新 MacPorts 的 sources.conf，并立即同步端口列表。自定义源支持 rsync、HTTP、HTTPS 或本地 file URL。")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)

                Button {
                    applyMacPortsSource()
                } label: {
                    HStack(spacing: 8) {
                        if isApplyingMacPortsSource {
                            ProgressView()
                                .controlSize(.small)
                        }
                        Text(isApplyingMacPortsSource ? "正在切换并同步…" : "切换并同步")
                    }
                }
                .disabled(
                    !portsManager.isMacPortsInstalled
                        || portsManager.state.isLoading
                        || isApplyingMacPortsSource
                        || selectedMacPortsSourceURL.isEmpty
                )

                if let macPortsSourceStatus {
                    Text(macPortsSourceStatus)
                        .font(.caption)
                        .foregroundStyle(macPortsSourceStatusIsError ? Color.red : Color.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }

            Section("应用更新") {
                Picker("App Store 地区", selection: $applicationUpdateStoreRegion) {
                    ForEach(AppStoreRegion.allCases) { region in
                        Text(region.title).tag(region.rawValue)
                    }
                }
                Text("检查 App Store 应用版本时使用所选地区目录。")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            Section("菜单栏监控") {
                Toggle("启用状态栏监控", isOn: Binding(
                    get: { settings.isEnabled },
                    set: { isEnabled in
                        settings.isEnabled = isEnabled
                        onMonitoringEnabledChanged(isEnabled)
                    }
                ))
                Text("在 macOS 菜单栏显示实时系统指标。")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                HStack {
                    Text(menuBarAgentService.statusDescription)
                        .font(.caption)
                    Spacer()
                    if menuBarAgentService.isChecking {
                        ProgressView().controlSize(.small)
                    }
                }
                if let errorMessage = menuBarAgentService.errorMessage {
                    Text(errorMessage)
                        .font(.caption)
                        .foregroundStyle(.red)
                }
                HStack {
                    if !menuBarAgentService.isEnabled
                        && (menuBarAgentService.status == .notRegistered
                            || menuBarAgentService.status == .notFound) {
                        Button("安装菜单栏服务") {
                            Task { await menuBarAgentService.register(using: portsManager) }
                        }
                        .disabled(menuBarAgentService.isChecking)
                    } else if menuBarAgentService.status == .requiresApproval {
                        Button("打开登录项设置") {
                            menuBarAgentService.openApprovalSettings()
                        }
                    }
                    Button("重新检测") {
                        Task { await menuBarAgentService.refreshStatus(using: portsManager) }
                    }
                    .disabled(menuBarAgentService.isChecking)
                }
            }

            Section("显示项目") {
                ForEach(MenuBarMetric.allCases) { metric in
                    Toggle(metric.title, isOn: settings.binding(for: metric))
                        .disabled(!settings.isEnabled)
                }
            }

            Section("BeagleX 工具") {
                Toggle("内存压力达到严重级别时自动清理", isOn: $automationManager.autoPurgeEnabled)
                    .disabled(automationManager.isLoadingPersistedState)
                Text("自动清理默认关闭；启用后需要管理员授权，并有五分钟冷却时间。")
                    .font(.caption)
                    .foregroundStyle(.secondary)

                Toggle("桌面显示 CPU、内存和网络", isOn: $desktopOverlayManager.isEnabled)
                Text("桌面浮窗会在不同 Space 中保持可见，不会接收键盘焦点。")
                    .font(.caption)
                    .foregroundStyle(.secondary)

                Picker("计划安全扫描", selection: $securityScheduler.schedule) {
                    ForEach(BeagleXSecurityScheduler.Schedule.allCases) { schedule in
                        Text(schedule.rawValue).tag(schedule)
                    }
                }
                Text("计划扫描会在 OSXUtility 运行期间执行。")
                    .font(.caption)
                    .foregroundStyle(.secondary)

                Toggle("登录时启动 OSXUtility", isOn: $startsAtLogin)
                    .disabled(isUpdatingLoginItem)
                    .onChange(of: startsAtLogin) { _, enabled in updateLoginItem(enabled: enabled) }
                if isUpdatingLoginItem {
                    ProgressView("正在更新登录项…")
                        .font(.caption)
                }
                Text(loginItemStatus)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                if let loginItemMessage {
                    Text(loginItemMessage)
                        .font(.caption)
                        .foregroundStyle(Color.red)
                }
            }

            Text("GPU、温度和风扇读数取决于显卡驱动公开的传感器数据；硬件未提供时会显示 --。")
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .formStyle(.grouped)
        .padding(.top, 8)
        .frame(minWidth: 460, minHeight: 660)
        .onChange(of: menuBarAgentService.isEnabled) { _, _ in
            onMonitoringEnabledChanged(settings.isEnabled)
        }
        .task {
            let status = await Task.detached(priority: .utility) {
                SMAppService.mainApp.status
            }.value
            loginItemServiceStatus = status
            startsAtLogin = status == .enabled
            currentMacPortsSource = await portsManager.reloadMacPortsSource()
            loadMacPortsSourceSelection()
        }
    }

    private var loginItemStatus: String {
        switch loginItemServiceStatus {
        case .enabled: "OSXUtility 已注册为登录项。"
        case .requiresApproval: "请在系统设置 → 通用 → 登录项中批准 OSXUtility。"
        case .notRegistered: "OSXUtility 当前不会在登录时启动。"
        case .notFound: "在当前 App 包中找不到登录项服务。"
        @unknown default: "macOS 登录项状态不可用。"
        }
    }

    private func updateLoginItem(enabled: Bool) {
        isUpdatingLoginItem = true
        loginItemMessage = nil
        OperationLogFile.shared.record("[操作] \(enabled ? "注册" : "移除") OSXUtility 登录项：开始")
        Task {
            let (errorMessage, status) = await Task.detached(priority: .userInitiated) {
                do {
                    if enabled {
                        try SMAppService.mainApp.register()
                    } else {
                        try SMAppService.mainApp.unregister()
                    }
                    return (nil as String?, SMAppService.mainApp.status)
                } catch {
                    return (error.localizedDescription, SMAppService.mainApp.status)
                }
            }.value
            loginItemServiceStatus = status
            isUpdatingLoginItem = false
            if let errorMessage {
                startsAtLogin = status == .enabled
                loginItemMessage = errorMessage
                OperationLogFile.shared.record("[操作] \(enabled ? "注册" : "移除") OSXUtility 登录项：失败，\(errorMessage)")
            } else {
                loginItemMessage = nil
                OperationLogFile.shared.record("[操作] \(enabled ? "注册" : "移除") OSXUtility 登录项：完成")
            }
        }
    }

    private var selectedMacPortsSourceURL: String {
        selectedMacPortsSourcePreset.sourceURL ?? customMacPortsSource.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private func loadMacPortsSourceSelection() {
        customMacPortsSource = currentMacPortsSource
        selectedMacPortsSourcePreset = MacPortsSourcePreset.allCases.first {
            $0.sourceURL == currentMacPortsSource
        } ?? .custom
    }

    private func applyMacPortsSource() {
        let source = selectedMacPortsSourceURL
        guard !source.isEmpty else { return }
        guard source != currentMacPortsSource else {
            macPortsSourceStatus = "当前已经使用该源。"
            macPortsSourceStatusIsError = false
            return
        }

        macPortsSourceStatus = nil
        isApplyingMacPortsSource = true
        Task {
            defer { isApplyingMacPortsSource = false }
            let operationFailure = await portsManager.withOperationLog(
                "Switch MacPorts source to \(source)",
                operation: {
                    await portsManager.switchMacPortsSource(to: source)
                    if case .error(let message) = portsManager.state { return message }
                    return nil
                },
                failureMessage: { $0 }
            )
            currentMacPortsSource = await portsManager.reloadMacPortsSource()

            if let operationFailure {
                macPortsSourceStatus = operationFailure
                macPortsSourceStatusIsError = true
            } else if case .error(let message) = portsManager.state {
                macPortsSourceStatus = message
                macPortsSourceStatusIsError = true
            } else if currentMacPortsSource == source {
                macPortsSourceStatus = "源已切换，MacPorts 端口列表已同步。"
                macPortsSourceStatusIsError = false
            } else {
                macPortsSourceStatus = "源切换未完成，请查看控制台日志。"
                macPortsSourceStatusIsError = true
            }
        }
    }

    private func saveAdministratorPassword() {
        let password = administratorPassword
        isSavingPassword = true
        passwordStatus = nil

        Task {
            defer { isSavingPassword = false }
            do {
                try await portsManager.withOperationLog("Verify and save administrator password") {
                    try await portsManager.rememberAdministratorPassword(password)
                }
                administratorPassword = ""
                passwordStatus = "密码已验证并保存。后续 MacPorts 操作会自动使用。"
                passwordStatusIsError = false
            } catch {
                passwordStatus = error.localizedDescription
                passwordStatusIsError = true
            }
        }
    }

    private func forgetAdministratorPassword() {
        isSavingPassword = true
        Task {
            defer { isSavingPassword = false }
            do {
                try await portsManager.withOperationLog("Forget saved administrator password") {
                    try await portsManager.forgetAdministratorPassword()
                }
                administratorPassword = ""
                passwordStatus = "已从钥匙串删除保存的密码。"
                passwordStatusIsError = false
            } catch {
                passwordStatus = error.localizedDescription
                passwordStatusIsError = true
            }
        }
    }
}
