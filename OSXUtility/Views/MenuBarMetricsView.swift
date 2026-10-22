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
                HStack(spacing: 0) {
                    ForEach(visibleMetrics) { metric in
                        if metric != visibleMetrics.first {
                            Rectangle()
                                .fill(Color.white.opacity(0.18))
                                .frame(width: 1, height: 18)
                        }
                        metricLabel(metric)
                            .padding(.horizontal, 8)
                    }
                }
                .padding(.vertical, 5)
                .background(Color(hex: 0x25324F), in: RoundedRectangle(cornerRadius: 6))
                .overlay {
                    RoundedRectangle(cornerRadius: 6)
                        .strokeBorder(Color.black.opacity(0.55), lineWidth: 1)
                }
                .shadow(color: .black.opacity(0.25), radius: 3, y: 1)
            }
        }
        .fixedSize()
        .accessibilityElement(children: .combine)
        .accessibilityLabel(accessibilitySummary)
    }

    @ViewBuilder
    private func metricLabel(_ metric: MenuBarMetric) -> some View {
        if metric == .network {
            HStack(spacing: 8) {
                networkRate(compactRate(monitor.snapshot.networkUploadBytesPerSecond), color: Color(hex: 0xFF4F55))
                networkRate(compactRate(monitor.snapshot.networkDownloadBytesPerSecond), color: Color(hex: 0x55A8FF))
            }
        } else {
            HStack(spacing: 5) {
                Text(metric.abbreviation)
                    .font(.system(size: 13, weight: .semibold, design: .rounded))
                    .foregroundStyle(Color(hex: 0xAAB6D0))
                Text(monitor.snapshot.value(for: metric))
                    .font(.system(size: 14, weight: .bold, design: .rounded))
                    .monospacedDigit()
                    .foregroundStyle(metric == .memory ? memoryUsageColor : Color.white)
                    .lineLimit(1)
            }
        }
    }

    private func networkRate(_ value: String, color: Color) -> some View {
        HStack(spacing: 5) {
            Circle()
                .fill(color)
                .frame(width: 7, height: 7)
            Text(value)
                .font(.system(size: 14, weight: .bold, design: .rounded))
                .monospacedDigit()
                .foregroundStyle(Color.white)
                .lineLimit(1)
        }
    }

    private func compactRate(_ bytesPerSecond: Double?) -> String {
        guard let bytesPerSecond else { return "--" }
        let kilobytesPerSecond = max(0, bytesPerSecond) / 1_024
        if kilobytesPerSecond >= 1_024 {
            return String(format: "%.1fM", kilobytesPerSecond / 1_024)
        }
        return "\(Int(kilobytesPerSecond.rounded()))K"
    }

    private func displayValue(for metric: MenuBarMetric) -> String {
        if metric == .network {
            return "Upload \(monitor.snapshot.networkUploadText), download \(monitor.snapshot.networkDownloadText)"
        }
        return monitor.snapshot.value(for: metric)
    }

    private var accessibilitySummary: String {
        guard !visibleMetrics.isEmpty else { return "System status. No metrics enabled." }
        let values = visibleMetrics.map { "\($0.abbreviation) \(displayValue(for: $0))" }
        return "System status: \(values.joined(separator: ", "))"
    }

    private var memoryUsageColor: Color {
        let usage = monitor.snapshot.memoryUsage ?? 0
        if usage >= 85 { return Color(hex: 0xFF4F55) }
        if usage >= 70 { return Color(hex: 0xFFB02E) }
        return Color.white
    }
}
