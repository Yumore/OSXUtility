import AppKit
import SwiftUI

struct MenuBarMetricsLabel: View {
    @EnvironmentObject private var settings: MenuBarMonitoringSettings
    @EnvironmentObject private var monitor: SystemMetricsMonitor

    private var visibleMetrics: [MenuBarMetric] {
        MenuBarMetric.allCases.filter(settings.isEnabled)
    }

    var body: some View {
        Group {
            if visibleMetrics.isEmpty {
                Image(systemName: "chart.bar.xaxis")
            } else {
                HStack(spacing: 7) {
                    ForEach(visibleMetrics) { metric in
                        if metric != visibleMetrics.first {
                            Rectangle()
                                .fill(.secondary.opacity(0.65))
                                .frame(width: 1, height: 25)
                        }
                        metricLabel(metric)
                    }
                }
            }
        }
        .font(.system(size: 10, weight: .medium, design: .monospaced))
        .foregroundStyle(.primary)
        .fixedSize()
    }

    @ViewBuilder
    private func metricLabel(_ metric: MenuBarMetric) -> some View {
        if metric == .network {
            VStack(spacing: 0) {
                abbreviationLabel(for: metric)
                HStack(spacing: 3) {
                    Text("↑\(monitor.snapshot.networkUploadText)")
                    Text("↓\(monitor.snapshot.networkDownloadText)")
                }
                .lineLimit(1)
            }
        } else {
            VStack(spacing: 0) {
                abbreviationLabel(for: metric)
                Text(monitor.snapshot.value(for: metric)).lineLimit(1)
            }
        }
    }

    private func abbreviationLabel(for metric: MenuBarMetric) -> some View {
        Text(metric.abbreviation)
            .font(.system(size: 8, weight: .medium, design: .monospaced))
    }
}

struct MenuBarMetricsWindow: View {
    @EnvironmentObject private var settings: MenuBarMonitoringSettings
    @EnvironmentObject private var monitor: SystemMetricsMonitor

    private var visibleMetrics: [MenuBarMetric] {
        MenuBarMetric.allCases.filter(settings.isEnabled)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("系统状态")
                .font(.headline)

            if visibleMetrics.isEmpty {
                Text("所有指标均已关闭。可在偏好设置中选择要显示的项目。")
                    .foregroundStyle(.secondary)
            } else {
                ForEach(visibleMetrics) { metric in
                    HStack {
                        Text(metric.title)
                        Spacer()
                        if metric == .network {
                            Text("↑\(monitor.snapshot.networkUploadText)  ↓\(monitor.snapshot.networkDownloadText)")
                        } else {
                            Text(monitor.snapshot.value(for: metric))
                        }
                    }
                    .font(.system(.body, design: .monospaced))
                }
            }

            Divider()

            SettingsLink {
                Label("状态栏偏好设置…", systemImage: "gearshape")
            }
            .buttonStyle(.plain)

            Button {
                NSApplication.shared.terminate(nil)
            } label: {
                Label("退出 OSXUtility", systemImage: "power")
            }
            .buttonStyle(.plain)
        }
        .padding(16)
        .frame(width: 330)
    }
}
