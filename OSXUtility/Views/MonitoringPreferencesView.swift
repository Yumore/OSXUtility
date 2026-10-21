import SwiftUI

struct MonitoringPreferencesView: View {
    @ObservedObject var settings: MenuBarMonitoringSettings

    var body: some View {
        Form {
            Section("菜单栏监控") {
                Toggle("启用状态栏监控", isOn: $settings.isEnabled)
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
        .frame(minWidth: 420, minHeight: 360)
    }
}
