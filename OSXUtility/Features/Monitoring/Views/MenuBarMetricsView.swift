import AppKit
import SwiftUI

struct MenuBarMetricsLabel: View {
    @EnvironmentObject private var statusService: MenuBarStatusService

    var body: some View {
        Group {
            if statusService.items.isEmpty {
                Image(systemName: "chart.bar.xaxis")
            } else {
                HStack(spacing: 0) {
                    ForEach(statusService.items) { item in
                        if item.metric != statusService.items.first?.metric {
                            Rectangle()
                                .fill(Color.white.opacity(0.18))
                                .frame(width: 1, height: 18)
                        }
                        metricLabel(item)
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
        .fixedSize(horizontal: true, vertical: false)
        .accessibilityElement(children: .combine)
        .accessibilityLabel(statusService.accessibilitySummary)
        .contextMenu {
            Button(ApplicationLanguage.localizedString("Quit"), role: .destructive) {
                NSApplication.shared.terminate(nil)
            }
        }
    }

    @ViewBuilder
    private func metricLabel(_ item: MenuBarStatusService.Item) -> some View {
        if item.metric == .network {
            HStack(spacing: 8) {
                networkRate(item.uploadValue ?? "--", color: Color(hex: 0xFF4F55))
                networkRate(item.downloadValue ?? "--", color: Color(hex: 0x55A8FF))
            }
        } else {
            HStack(spacing: 5) {
                Text(item.metric.abbreviation)
                    .font(.system(size: 13, weight: .semibold, design: .rounded))
                    .foregroundStyle(Color(hex: 0xAAB6D0))
                Text(item.value)
                    .font(.system(size: 14, weight: .bold, design: .rounded))
                    .monospacedDigit()
                    .foregroundStyle(memoryColor(for: item.memoryLevel))
                    .lineLimit(1)
            }
        }
    }

    private func memoryColor(for level: MenuBarStatusService.MemoryLevel) -> Color {
        switch level {
        case .normal: Color.white
        case .warning: Color(hex: 0xFFB02E)
        case .critical: Color(hex: 0xFF4F55)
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

}
