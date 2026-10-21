import SwiftUI

struct MonitoringPreferencesView: View {
    @ObservedObject var settings: MenuBarMonitoringSettings
    var onMonitoringEnabledChanged: (Bool) -> Void = { _ in }
    @AppStorage("appearanceMode") private var appearanceMode: AppearanceMode = .system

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
        .frame(minWidth: 420, minHeight: 420)
    }
}
