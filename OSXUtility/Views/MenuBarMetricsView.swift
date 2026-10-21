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
                HStack(spacing: 5) {
                    Circle()
                        .fill(pressureColor)
                        .frame(width: 6, height: 6)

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
        .accessibilityElement(children: .combine)
        .accessibilityLabel(accessibilitySummary)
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

    private func displayValue(for metric: MenuBarMetric) -> String {
        if metric == .network {
            return "↑\(monitor.snapshot.networkUploadText) ↓\(monitor.snapshot.networkDownloadText)"
        }
        return monitor.snapshot.value(for: metric)
    }

    private var accessibilitySummary: String {
        guard !visibleMetrics.isEmpty else { return "System status. No metrics enabled." }
        let values = visibleMetrics.map { "\($0.abbreviation) \(displayValue(for: $0))" }
        return "System status: \(values.joined(separator: ", "))"
    }

    private var pressureColor: Color {
        if let pressure = monitor.snapshot.memoryPressure {
            switch pressure {
            case .normal: return Color(hex: 0x00C805)
            case .warning: return Color(hex: 0xFFB02E)
            case .critical: return Color(hex: 0xFF453A)
            }
        }

        guard let usage = monitor.snapshot.memoryUsage else { return Color.secondary }
        if usage >= 85 { return Color(hex: 0xFF453A) }
        if usage >= 70 { return Color(hex: 0xFFB02E) }
        return Color(hex: 0x00C805)
    }
}
