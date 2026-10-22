import SwiftUI

struct OSXStatsView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @EnvironmentObject private var metricsMonitor: SystemMetricsMonitor
    @EnvironmentObject private var automationManager: BeagleXAutomationManager
    @StateObject private var statsManager = OSXStatsManager()
    @State private var monitorSession = UUID()
    @State private var selectedSection: Section = .statistics

    private enum Section: String, CaseIterable {
        case statistics = "System Stats"
        case memoryMonitor = "Memory Monitor"
    }

    private var snapshot: SystemMetricsSnapshot { metricsMonitor.snapshot }

    var body: some View {
        VStack(spacing: 0) {
            Picker("Statistics", selection: $selectedSection) {
                ForEach(Section.allCases, id: \.self) { section in
                    Text(section.rawValue).tag(section)
                }
            }
            .pickerStyle(.segmented)
            .frame(maxWidth: 360)
            .padding(.horizontal, 24)
            .padding(.vertical, 14)

            Group {
                switch selectedSection {
                case .statistics:
                    statisticsDashboard
                case .memoryMonitor:
                    BeagleXMemoryMonitorView(automationManager: automationManager)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(Color.surfacePrimary)
        .navigationTitle("OSXStats")
    }

    private var statisticsDashboard: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                header
                memoryOverview
                systemMetricsGrid
                memoryBreakdown
                processList

                Text("OSXStats and the existing menu bar status monitor share the same system sampler. Detailed polling runs only while this page is open.")
                    .font(.caption)
                    .foregroundStyle(Color.textTertiary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: 980, alignment: .leading)
            .padding(24)
            .frame(maxWidth: .infinity, alignment: .top)
        }
        .background(Color.surfacePrimary)
        .onAppear {
            metricsMonitor.beginDetailedStatsSession(monitorSession)
        }
        .onDisappear {
            metricsMonitor.endDetailedStatsSession(monitorSession)
        }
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
    }

    private var header: some View {
        HStack(spacing: 14) {
            Image(systemName: "chart.xyaxis.line")
                .font(.system(size: 30))
                .foregroundStyle(Color.brandPrimary)
                .frame(width: 56, height: 56)
                .background(Color.brandPrimary.opacity(0.12), in: RoundedRectangle(cornerRadius: 14))

            VStack(alignment: .leading, spacing: 4) {
                Text("OSXStats")
                    .font(.largeTitle.bold())
                    .foregroundStyle(Color.textPrimary)
                Text("Live memory, system, and process statistics")
                    .font(.subheadline)
                    .foregroundStyle(Color.textSecondary)
            }

            Spacer()

            Button {
                Task { await statsManager.refreshProcesses() }
            } label: {
                Label("Refresh Processes", systemImage: "arrow.clockwise")
            }
            .buttonStyle(.themeSecondary)
            .disabled(statsManager.isRefreshingProcesses)

            Button {
                portsManager.appendConsoleLog("[OSXStats] Requesting privileged memory purge…")
                Task {
                    await statsManager.purgeMemory(using: portsManager)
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
            .buttonStyle(.themePrimary)
            .disabled(statsManager.isPurgingMemory || portsManager.state.isLoading)
            .help("Requests administrator authorization to run the macOS memory purge command.")
        }
    }

    @ViewBuilder
    private var memoryOverview: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack(alignment: .firstTextBaseline) {
                Label("Memory", systemImage: "memorychip")
                    .font(.headline)
                    .foregroundStyle(Color.textPrimary)
                Spacer()
                if let pressure = snapshot.memoryPressure {
                    Text("Pressure: \(pressure.title)")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(pressureColor(pressure))
                }
            }

            if let used = snapshot.memoryUsedBytes,
               let total = snapshot.memoryTotalBytes,
               let percent = snapshot.memoryUsedPercent {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text("\(Int(percent.rounded()))%")
                        .font(.system(size: 42, weight: .bold, design: .rounded))
                        .monospacedDigit()
                        .foregroundStyle(pressureColor(snapshot.memoryPressure))
                    Text("\(formatBytes(used)) of \(formatBytes(total)) used")
                        .font(.subheadline)
                        .foregroundStyle(Color.textSecondary)
                }
                ProgressView(value: percent, total: 100)
                    .tint(pressureColor(snapshot.memoryPressure))

                HStack {
                    Label("Free \(formatBytes(snapshot.memoryFreeBytes))", systemImage: "checkmark.circle")
                    Spacer()
                    Label("Swap in \(formatRate(snapshot.swapInBytesPerSecond))", systemImage: "arrow.down.right")
                    Label("Swap out \(formatRate(snapshot.swapOutBytesPerSecond))", systemImage: "arrow.up.right")
                }
                .font(.caption.monospaced())
                .foregroundStyle(Color.textSecondary)
            } else {
                ProgressView("Collecting memory statistics…")
                    .font(.subheadline)
            }

            if !statsManager.statusMessage.isEmpty && statsManager.statusMessage != "Ready" {
                Text(statsManager.statusMessage)
                    .font(.caption)
                    .foregroundStyle(Color.textSecondary)
                    .textSelection(.enabled)
            }
        }
        .padding(20)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var systemMetricsGrid: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 170), spacing: 14)], spacing: 14) {
            metricCard("CPU", value: snapshot.value(for: .cpu), icon: "cpu")
            metricCard("GPU", value: snapshot.value(for: .gpu), icon: "sparkles")
            metricCard("Storage", value: snapshot.value(for: .storage), icon: "internaldrive")
            metricCard("Temperature", value: snapshot.value(for: .sensor), icon: "thermometer.medium")
            metricCard("Fan", value: snapshot.value(for: .fan), icon: "fan")
            metricCard(
                "Network",
                value: "↑ \(snapshot.networkUploadText)  ↓ \(snapshot.networkDownloadText)",
                icon: "network"
            )
        }
    }

    private var memoryBreakdown: some View {
        VStack(alignment: .leading, spacing: 14) {
            Label("Memory Breakdown", systemImage: "chart.pie")
                .font(.headline)
                .foregroundStyle(Color.textPrimary)

            LazyVGrid(columns: [GridItem(.adaptive(minimum: 150), spacing: 12)], spacing: 12) {
                breakdownValue("Active", bytes: snapshot.memoryActiveBytes)
                breakdownValue("Wired", bytes: snapshot.memoryWiredBytes)
                breakdownValue("Compressed", bytes: snapshot.memoryCompressedBytes)
                breakdownValue("Free", bytes: snapshot.memoryFreeBytes)
            }
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var processList: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Label("Top Processes by Memory", systemImage: "list.number")
                    .font(.headline)
                    .foregroundStyle(Color.textPrimary)
                Spacer()
                if statsManager.isRefreshingProcesses {
                    ProgressView()
                        .controlSize(.small)
                } else {
                    Text("Refreshes every 5 seconds")
                        .font(.caption)
                        .foregroundStyle(Color.textTertiary)
                }
            }

            if statsManager.processes.isEmpty {
                Text("Process statistics are not available yet.")
                    .font(.subheadline)
                    .foregroundStyle(Color.textSecondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
            } else {
                ForEach(statsManager.processes) { process in
                    HStack(spacing: 12) {
                        Text("\(process.pid)")
                            .font(.caption.monospaced())
                            .foregroundStyle(Color.textTertiary)
                            .frame(width: 56, alignment: .trailing)
                        Text(process.name)
                            .font(.subheadline)
                            .foregroundStyle(Color.textPrimary)
                            .lineLimit(1)
                            .truncationMode(.middle)
                        Spacer(minLength: 8)
                        Text(formatBytes(process.memoryBytes))
                            .font(.caption.monospaced())
                            .foregroundStyle(Color.textSecondary)
                        Text(String(format: "%.1f%% CPU", process.cpuPercent))
                            .font(.caption.monospaced())
                            .foregroundStyle(Color.textSecondary)
                            .frame(width: 92, alignment: .trailing)
                    }
                    .padding(.vertical, 7)
                    if process.id != statsManager.processes.last?.id {
                        Divider()
                    }
                }
            }
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private func metricCard(_ title: String, value: String, icon: String) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Label(title, systemImage: icon)
                .font(.caption.weight(.medium))
                .foregroundStyle(Color.textSecondary)
            Text(value)
                .font(.system(.title3, design: .monospaced).weight(.semibold))
                .monospacedDigit()
                .foregroundStyle(Color.textPrimary)
                .lineLimit(1)
                .minimumScaleFactor(0.75)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(16)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private func breakdownValue(_ title: String, bytes: UInt64?) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(title)
                .font(.caption)
                .foregroundStyle(Color.textSecondary)
            Text(formatBytes(bytes))
                .font(.system(.body, design: .monospaced).weight(.semibold))
                .foregroundStyle(Color.textPrimary)
                .monospacedDigit()
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(12)
        .background(Color.surfacePrimary, in: RoundedRectangle(cornerRadius: 10))
    }

    private func formatBytes(_ bytes: UInt64?) -> String {
        guard let bytes else { return "--" }
        return ByteCountFormatter.string(fromByteCount: Int64(clamping: bytes), countStyle: .memory)
    }

    private func formatRate(_ bytesPerSecond: Double?) -> String {
        guard let bytesPerSecond else { return "--/s" }
        return "\(formatBytes(UInt64(max(0, bytesPerSecond))))/s"
    }

    private func pressureColor(_ pressure: SystemMetricsSnapshot.MemoryPressure?) -> Color {
        switch pressure {
        case .normal: return Color.statusSuccess
        case .warning: return Color.statusWarning
        case .critical: return Color.statusError
        case nil: return Color.brandPrimary
        }
    }
}
