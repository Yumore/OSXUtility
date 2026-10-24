import Charts
import SwiftUI

struct OSXStatsView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @EnvironmentObject private var metricsMonitor: SystemMetricsMonitor
    @EnvironmentObject private var automationManager: BeagleXAutomationManager
    @StateObject private var statsManager = OSXStatsManager()
    @State private var monitorSession = UUID()
    @State private var selectedSection: Section = .statistics
    @State private var selectedProcessSort: ProcessSort = .memory
    @State private var cpuHistory: [CPUHistoryPoint] = []

    private enum Section: String, CaseIterable {
        case statistics = "System Stats"
        case memoryMonitor = "Memory Monitor"
    }

    private enum ProcessSort: String, CaseIterable, Identifiable {
        case memory = "Memory"
        case cpu = "CPU"

        var id: Self { self }
    }

    private struct CPUHistoryPoint: Identifiable {
        let id = UUID()
        let date: Date
        let usagePercent: Double
    }

    private var snapshot: SystemMetricsSnapshot { metricsMonitor.snapshot }

    private var visibleProcesses: [OSXStatsProcess] {
        switch selectedProcessSort {
        case .memory:
            Array(statsManager.processes.sorted { $0.memoryBytes > $1.memoryBytes }.prefix(10))
        case .cpu:
            Array(statsManager.processes.sorted { $0.cpuPercent > $1.cpuPercent }.prefix(10))
        }
    }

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
                cpuDetails
                systemMetricsGrid
                cpuHistoryChart
                diskCapacity
                batteryOverview
                systemInformation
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
            cpuHistory.removeAll()
        }
        .onChange(of: snapshot.sampledAt) { _, date in
            guard let usage = snapshot.cpuUsage else { return }
            cpuHistory.append(CPUHistoryPoint(date: date, usagePercent: usage))
            if cpuHistory.count > 60 {
                cpuHistory.removeFirst(cpuHistory.count - 60)
            }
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
                Task {
                    await portsManager.withOperationLog("Refresh system process list") {
                        await statsManager.refreshProcesses()
                    }
                }
            } label: {
                if statsManager.isRefreshingProcesses {
                    ProgressView().controlSize(.small)
                    Text("Refreshing…")
                } else {
                    Label("Refresh Processes", systemImage: "arrow.clockwise")
                }
            }
            .buttonStyle(.themeSecondary)
            .disabled(statsManager.isRefreshingProcesses)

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

    private var cpuDetails: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack {
                Label("CPU Details", systemImage: "cpu")
                    .font(.headline)
                    .foregroundStyle(Color.textPrimary)
                Spacer()
                if let details = snapshot.cpuDetails {
                    Text("\(details.logicalCoreCount) logical cores · \(details.thermalCondition.title)")
                        .font(.caption)
                        .foregroundStyle(Color.textSecondary)
                }
            }

            if let details = snapshot.cpuDetails {
                HStack(spacing: 16) {
                    detailValue("User", value: "\(Int(details.userUsagePercent.rounded()))%")
                    detailValue("System", value: "\(Int(details.systemUsagePercent.rounded()))%")
                    detailValue("Load average", value: details.loadAverage.map { String(format: "%.2f", $0) }.joined(separator: " / "))
                }

                Text(details.processorName)
                    .font(.caption)
                    .foregroundStyle(Color.textTertiary)

                LazyVGrid(columns: [GridItem(.adaptive(minimum: 130), spacing: 12)], spacing: 10) {
                    ForEach(Array(details.perCoreUsagePercent.enumerated()), id: \.offset) { index, usage in
                        VStack(alignment: .leading, spacing: 5) {
                            HStack {
                                Text("Core \(index + 1)")
                                    .font(.caption)
                                    .foregroundStyle(Color.textSecondary)
                                Spacer()
                                Text("\(Int(usage.rounded()))%")
                                    .font(.caption.monospacedDigit())
                                    .foregroundStyle(Color.textPrimary)
                            }
                            ProgressView(value: usage, total: 100)
                                .tint(usage >= 80 ? Color.statusWarning : Color.brandPrimary)
                        }
                    }
                }
            } else {
                ProgressView("Collecting per-core CPU statistics…")
                    .font(.subheadline)
            }
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var cpuHistoryChart: some View {
        VStack(alignment: .leading, spacing: 12) {
            Label("Recent CPU Usage", systemImage: "chart.xyaxis.line")
                .font(.headline)
                .foregroundStyle(Color.textPrimary)

            if cpuHistory.count < 2 {
                Text("CPU history appears as the monitor collects readings.")
                    .font(.subheadline)
                    .foregroundStyle(Color.textSecondary)
                    .frame(maxWidth: .infinity, minHeight: 120, alignment: .leading)
            } else {
                Chart(cpuHistory) { point in
                    AreaMark(
                        x: .value("Time", point.date),
                        y: .value("CPU", point.usagePercent)
                    )
                    .foregroundStyle(Color.brandPrimary.opacity(0.12))

                    LineMark(
                        x: .value("Time", point.date),
                        y: .value("CPU", point.usagePercent)
                    )
                    .foregroundStyle(Color.brandPrimary)
                }
                .chartYScale(domain: 0...100)
                .chartYAxisLabel("Usage %")
                .frame(height: 150)
            }
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    @ViewBuilder
    private var diskCapacity: some View {
        if let total = snapshot.storageTotalBytes,
           let available = snapshot.storageAvailableBytes {
            VStack(alignment: .leading, spacing: 14) {
                Label("Startup Disk", systemImage: "internaldrive")
                    .font(.headline)
                    .foregroundStyle(Color.textPrimary)

                ProgressView(value: snapshot.storageUsage ?? 0, total: 100)
                    .tint(Color.brandPrimary)

                HStack {
                    detailValue("Used", value: "\(Int((snapshot.storageUsage ?? 0).rounded()))% · \(formatBytes(total - min(total, available)))")
                    Spacer()
                    detailValue("Available", value: formatBytes(available))
                }
            }
            .padding(18)
            .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
        }
    }

    @ViewBuilder
    private var batteryOverview: some View {
        if let battery = snapshot.batteryDetails {
            VStack(alignment: .leading, spacing: 14) {
                Label("Battery", systemImage: "battery.100")
                    .font(.headline)
                    .foregroundStyle(Color.textPrimary)

                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text("\(Int(battery.currentCapacityPercent.rounded()))%")
                        .font(.system(size: 32, weight: .bold, design: .rounded))
                        .monospacedDigit()
                        .foregroundStyle(Color.textPrimary)
                    Text(battery.isCharging ? "Charging" : battery.isPluggedIn ? "Connected to power" : "On battery")
                        .font(.subheadline)
                        .foregroundStyle(Color.textSecondary)
                }

                ProgressView(value: battery.currentCapacityPercent, total: 100)
                    .tint(battery.currentCapacityPercent <= 20 ? Color.statusWarning : Color.brandPrimary)

                HStack(spacing: 18) {
                    if let health = battery.healthPercent {
                        detailValue("Health", value: "\(Int(health.rounded()))%")
                    }
                    if let cycles = battery.cycleCount {
                        detailValue("Cycle count", value: "\(cycles)")
                    }
                    if let minutes = battery.estimatedTimeMinutes {
                        detailValue(battery.isCharging ? "Time to full" : "Time remaining", value: formatDuration(minutes: minutes))
                    }
                }
            }
            .padding(18)
            .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
        }
    }

    private var systemInformation: some View {
        VStack(alignment: .leading, spacing: 12) {
            Label("System Information", systemImage: "desktopcomputer")
                .font(.headline)
                .foregroundStyle(Color.textPrimary)

            if let information = snapshot.systemInformation {
                informationRow("Model", value: information.modelIdentifier)
                informationRow("Processor", value: information.processorName)
                informationRow("Logical cores", value: "\(information.logicalCoreCount)")
                informationRow("macOS", value: information.operatingSystemVersion)
                informationRow("Uptime", value: formatUptime(information.uptimeSeconds))
            } else {
                ProgressView("Reading system information…")
                    .font(.subheadline)
            }
        }
        .padding(18)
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
                Label("Top Processes by \(selectedProcessSort.rawValue)", systemImage: "list.number")
                    .font(.headline)
                    .foregroundStyle(Color.textPrimary)
                Spacer()
                Picker("Sort by", selection: $selectedProcessSort) {
                    ForEach(ProcessSort.allCases) { sort in
                        Text(sort.rawValue).tag(sort)
                    }
                }
                .pickerStyle(.segmented)
                .frame(width: 150)
                if statsManager.isRefreshingProcesses {
                    ProgressView()
                        .controlSize(.small)
                } else {
                    Text("Refreshes every 5 seconds")
                        .font(.caption)
                        .foregroundStyle(Color.textTertiary)
                }
            }

            if visibleProcesses.isEmpty {
                Text("Process statistics are not available yet.")
                    .font(.subheadline)
                    .foregroundStyle(Color.textSecondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
            } else {
                ForEach(visibleProcesses) { process in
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
                    if process.id != visibleProcesses.last?.id {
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

    private func detailValue(_ title: String, value: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title)
                .font(.caption)
                .foregroundStyle(Color.textSecondary)
            Text(value.isEmpty ? "--" : value)
                .font(.system(.subheadline, design: .monospaced).weight(.semibold))
                .foregroundStyle(Color.textPrimary)
                .lineLimit(1)
                .minimumScaleFactor(0.75)
        }
    }

    private func informationRow(_ title: String, value: String) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(title)
                .font(.subheadline)
                .foregroundStyle(Color.textSecondary)
            Spacer()
            Text(value)
                .font(.subheadline.monospaced())
                .foregroundStyle(Color.textPrimary)
                .multilineTextAlignment(.trailing)
                .textSelection(.enabled)
        }
    }

    private func formatBytes(_ bytes: UInt64?) -> String {
        guard let bytes else { return "--" }
        return ByteCountFormatter.string(fromByteCount: Int64(clamping: bytes), countStyle: .memory)
    }

    private func formatRate(_ bytesPerSecond: Double?) -> String {
        guard let bytesPerSecond else { return "--/s" }
        return "\(formatBytes(UInt64(max(0, bytesPerSecond))))/s"
    }

    private func formatDuration(minutes: Int) -> String {
        let hours = minutes / 60
        let remainingMinutes = minutes % 60
        return hours > 0 ? "\(hours)h \(remainingMinutes)m" : "\(remainingMinutes)m"
    }

    private func formatUptime(_ seconds: TimeInterval) -> String {
        let totalMinutes = max(0, Int(seconds / 60))
        let days = totalMinutes / (24 * 60)
        let hours = totalMinutes % (24 * 60) / 60
        let minutes = totalMinutes % 60
        if days > 0 {
            return "\(days)d \(hours)h \(minutes)m"
        }
        return "\(hours)h \(minutes)m"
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
