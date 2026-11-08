import AppKit
import SwiftUI

struct MenuBarMetricsWindow: View {
    @EnvironmentObject private var settings: MenuBarMonitoringSettings
    @EnvironmentObject private var monitor: SystemMetricsMonitor
    @EnvironmentObject private var portsManager: PortsManager
    @Environment(\.openWindow) private var openWindow
    @AppStorage("applicationLanguage") private var applicationLanguage = ApplicationLanguage.system.rawValue
    @StateObject private var statsManager = OSXStatsManager()
    @State private var statsSession = UUID()

    private let background = Color(hex: 0x0A0F1C)
    private let secondaryText = Color(hex: 0xC8CCD6)
    private let mutedText = Color(hex: 0x6E7484)
    private let cardBackground = Color.white.opacity(0.04)
    private let separator = Color.white.opacity(0.08)

    private var visibleMetrics: [MenuBarMetric] {
        MenuBarMetric.allCases.filter(settings.isEnabled)
    }

    private var applicationLocale: Locale {
        ApplicationLanguage.locale(for: applicationLanguage)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            header
            memoryStats
            metricsSection
            processSection

            Button {
                portsManager.appendConsoleLog("[OSXStats] Requesting privileged memory purge…")
                Task {
                    await portsManager.withOperationLog(
                        "Purge macOS memory caches",
                        operation: { await statsManager.purgeMemory(using: portsManager) },
                        failureMessage: { _ in
                            statsManager.statusMessage.hasPrefix("Memory purge failed")
                                ? statsManager.statusMessage
                                : nil
                        }
                    )
                    portsManager.appendConsoleLog("[OSXStats] \(statsManager.statusMessage)")
                }
            } label: {
                if statsManager.isPurgingMemory {
                    ProgressView()
                        .controlSize(.small)
                    Text("Purging…")
                } else {
                    Label("Purge Memory", systemImage: "arrow.down.to.line.compact")
                }
            }
            .buttonStyle(.borderedProminent)
            .tint(Color(hex: 0x00C805))
            .disabled(statsManager.isPurgingMemory || portsManager.state.isLoading)

            if statsManager.statusMessage != "Ready" {
                Text(ApplicationLanguage.localizedString(statsManager.statusMessage))
                    .font(.caption)
                    .foregroundStyle(secondaryText)
                    .fixedSize(horizontal: false, vertical: true)
            }

            Rectangle()
                .fill(separator)
                .frame(height: 1)

            HStack {
                Button("Open Window") { openWindow(id: "main") }
                    .buttonStyle(.plain)
                    .foregroundStyle(secondaryText)
                Spacer()
                SettingsLink {
                    Label("Preferences…", systemImage: "gearshape")
                }
                .buttonStyle(.plain)
                .foregroundStyle(secondaryText)
                Spacer()
                Button("Quit") { NSApplication.shared.terminate(nil) }
                    .buttonStyle(.plain)
                    .foregroundStyle(mutedText)
                    .keyboardShortcut("q")
            }
            .font(.caption)
        }
        .padding(14)
        .frame(width: 310)
        .background(background)
        .preferredColorScheme(.dark)
        .onAppear { monitor.beginDetailedStatsSession(statsSession) }
        .onDisappear { monitor.endDetailedStatsSession(statsSession) }
        .task {
            while !Task.isCancelled {
                await statsManager.refreshProcesses()
                do {
                    try await Task.sleep(for: .seconds(5))
                } catch {
                    return
                }
            }
        }
        .environment(\.locale, applicationLocale)
    }

    private var header: some View {
        HStack {
            Text("OSXUtility")
                .font(.system(size: 15, weight: .semibold, design: .rounded))
                .foregroundStyle(Color(hex: 0xF5F5F7))
            Spacer()
            if let pressure = monitor.snapshot.memoryPressure {
                pressureBadge(pressure)
            }
        }
    }

    @ViewBuilder
    private var memoryStats: some View {
        if let used = monitor.snapshot.memoryUsedBytes,
           let total = monitor.snapshot.memoryTotalBytes,
           let percent = monitor.snapshot.memoryUsedPercent {
            VStack(spacing: 9) {
                statRow("Used", value: formatBytes(used), color: accentColor, fraction: percent / 100)
                statRow("Unused", value: formatBytes(monitor.snapshot.memoryFreeBytes), color: pressureColor)
                statRow("Compressor", value: formatBytes(monitor.snapshot.memoryCompressedBytes), color: Color(hex: 0xFFB02E))
                HStack {
                    Text("Total")
                    Spacer()
                    Text(formatBytes(total))
                }
                .font(.system(size: 12, weight: .medium, design: .monospaced))
                .foregroundStyle(secondaryText)
                if let swapOut = monitor.snapshot.swapOutBytesPerSecond, swapOut > 0 {
                    statRow("Swap out", value: "\(formatRate(swapOut))/s", color: Color(hex: 0xFF453A))
                }
            }
            .padding(12)
            .background(cardBackground, in: RoundedRectangle(cornerRadius: 11))
        } else {
            HStack(spacing: 8) {
                ProgressView()
                    .controlSize(.small)
                Text("Sampling memory…")
                    .font(.caption)
                    .foregroundStyle(mutedText)
            }
            .padding(.vertical, 5)
        }
    }

    private var metricsSection: some View {
        VStack(alignment: .leading, spacing: 7) {
            Text("SYSTEM METRICS")
                .font(.system(size: 10, weight: .bold))
                .tracking(1.2)
                .foregroundStyle(mutedText)

            if visibleMetrics.isEmpty {
                Text("All menu bar metrics are turned off. Choose items in Preferences.")
                    .font(.caption)
                    .foregroundStyle(mutedText)
                    .fixedSize(horizontal: false, vertical: true)
            } else {
                ForEach(visibleMetrics) { metric in
                    HStack {
                        Text(ApplicationLanguage.localizedString(metricName(metric)))
                            .foregroundStyle(mutedText)
                        Spacer()
                        Text(metricValue(metric))
                            .foregroundStyle(secondaryText)
                    }
                    .font(.system(size: 12, weight: .medium, design: .monospaced))
                }
            }
        }
    }

    private var processSection: some View {
        VStack(alignment: .leading, spacing: 7) {
            Text("TOP PROCESSES")
                .font(.system(size: 10, weight: .bold))
                .tracking(1.2)
                .foregroundStyle(mutedText)

            if statsManager.topProcessesByMemory.isEmpty {
                Text("Process data is not available yet.")
                    .font(.caption)
                    .foregroundStyle(mutedText)
            } else {
                ForEach(statsManager.topProcessesByMemory.prefix(5)) { process in
                    HStack(spacing: 8) {
                        Text(process.name)
                            .lineLimit(1)
                            .truncationMode(.middle)
                            .foregroundStyle(secondaryText)
                        Spacer(minLength: 4)
                        Text(formatBytes(process.memoryBytes))
                            .foregroundStyle(mutedText)
                    }
                    .font(.system(size: 11, weight: .medium, design: .monospaced))
                }
            }
        }
        .padding(.top, 2)
    }

    private func statRow(_ title: String, value: String, color: Color, fraction: Double? = nil) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(ApplicationLanguage.localizedString(title))
                    .font(.system(size: 12))
                    .foregroundStyle(mutedText)
                Spacer()
                Text(value)
                    .font(.system(size: 13, weight: .medium, design: .monospaced))
                    .foregroundStyle(color)
            }
            if let fraction {
                GeometryReader { geometry in
                    ZStack(alignment: .leading) {
                        Capsule().fill(separator)
                        Capsule()
                            .fill(color)
                            .frame(width: max(2, geometry.size.width * min(1, max(0, fraction))))
                    }
                }
                .frame(height: 4)
            }
        }
    }

    private func pressureBadge(_ pressure: SystemMetricsSnapshot.MemoryPressure) -> some View {
        let title: String
        switch pressure {
        case .normal: title = "Healthy"
        case .warning: title = "Warn"
        case .critical: title = "Critical"
        }
        let color = pressureColor
        return Text(ApplicationLanguage.localizedString(title).uppercased())
            .font(.system(size: 9, weight: .bold))
            .tracking(1)
            .foregroundStyle(color)
            .padding(.horizontal, 8)
            .padding(.vertical, 3)
            .background(color.opacity(0.15), in: Capsule())
            .overlay(Capsule().strokeBorder(color.opacity(0.3), lineWidth: 1))
    }

    private var pressureColor: Color {
        switch monitor.snapshot.memoryPressure {
        case .normal: Color(hex: 0x00C805)
        case .warning: Color(hex: 0xFFB02E)
        case .critical: Color(hex: 0xFF453A)
        case nil: accentColor
        }
    }

    private var accentColor: Color { Color(hex: 0x00C805) }

    private func metricName(_ metric: MenuBarMetric) -> String {
        switch metric {
        case .cpu: "CPU"
        case .gpu: "GPU"
        case .memory: "Memory"
        case .storage: "Storage"
        case .sensor: "Temperature"
        case .fan: "Fan"
        case .network: "Network"
        }
    }

    private func metricValue(_ metric: MenuBarMetric) -> String {
        if metric == .network {
            return "↑\(monitor.snapshot.networkUploadText)  ↓\(monitor.snapshot.networkDownloadText)"
        }
        return monitor.snapshot.value(for: metric)
    }

    private func formatBytes(_ bytes: UInt64?) -> String {
        guard let bytes else { return "--" }
        return ByteCountFormatter.string(fromByteCount: Int64(clamping: bytes), countStyle: .memory)
    }

    private func formatRate(_ bytesPerSecond: Double) -> String {
        ByteCountFormatter.string(fromByteCount: Int64(max(0, bytesPerSecond)), countStyle: .memory)
    }
}
