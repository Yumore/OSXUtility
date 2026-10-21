import SwiftUI

struct MonitoringPreferencesView: View {
    @ObservedObject var settings: MenuBarMonitoringSettings
    @ObservedObject var portsManager: PortsManager
    var onMonitoringEnabledChanged: (Bool) -> Void = { _ in }
    @AppStorage("appearanceMode") private var appearanceMode: AppearanceMode = .system
    @State private var administratorPassword = ""
    @State private var isSavingPassword = false
    @State private var passwordStatus: String?
    @State private var passwordStatusIsError = false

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
        .frame(minWidth: 420, minHeight: 500)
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
