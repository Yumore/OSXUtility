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

    @ObservedObject var settings: MenuBarMonitoringSettings
    @ObservedObject var portsManager: PortsManager
    var onMonitoringEnabledChanged: (Bool) -> Void = { _ in }
    @AppStorage("appearanceMode") private var appearanceMode: AppearanceMode = .system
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
            }

            Section("显示项目") {
                ForEach(MenuBarMetric.allCases) { metric in
                    Toggle(metric.title, isOn: settings.binding(for: metric))
                        .disabled(!settings.isEnabled)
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
        .onAppear {
            currentMacPortsSource = portsManager.reloadMacPortsSource()
            loadMacPortsSourceSelection()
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
            await portsManager.switchMacPortsSource(to: source)
            currentMacPortsSource = portsManager.reloadMacPortsSource()

            if case .error(let message) = portsManager.state {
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
                try await portsManager.rememberAdministratorPassword(password)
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
        do {
            try portsManager.forgetAdministratorPassword()
            administratorPassword = ""
            passwordStatus = "已从钥匙串删除保存的密码。"
            passwordStatusIsError = false
        } catch {
            passwordStatus = error.localizedDescription
            passwordStatusIsError = true
        }
    }
}
