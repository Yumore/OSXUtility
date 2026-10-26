import Charts
import SwiftUI

struct BeagleXMemoryMonitorView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @EnvironmentObject private var metricsMonitor: SystemMetricsMonitor
    @ObservedObject var automationManager: BeagleXAutomationManager
    @State private var processToStop: OSXStatsProcess?
    @State private var actionError: String?
    @State private var isStoppingProcess = false

    private var snapshot: SystemMetricsSnapshot { metricsMonitor.snapshot }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                header
                memoryCard
                memoryHistory
                smartSuggestions
                processList
            }
            .frame(maxWidth: 1050, alignment: .leading)
            .padding(24)
            .frame(maxWidth: .infinity, alignment: .top)
        }
        .background(Color.surfacePrimary)
        .alert("Stop Process?", isPresented: Binding(
            get: { processToStop != nil },
            set: { if !$0 { processToStop = nil } }
        )) {
            Button("Cancel", role: .cancel) { processToStop = nil }
            Button(role: .destructive) { stopSelectedProcess() } label: {
                if isStoppingProcess {
                    ProgressView().controlSize(.small)
                    Text("Stopping…")
                } else {
                    Text("Stop")
                }
            }
        } message: {
            Text("Send a normal termination signal to \(processToStop?.name ?? "this process")? Unsaved work may be lost.")
        }
        .alert("Could Not Stop Process", isPresented: Binding(
            get: { actionError != nil },
            set: { if !$0 { actionError = nil } }
        )) {
            Button("OK", role: .cancel) { actionError = nil }
        } message: {
            Text(actionError ?? "")
        }
    }

    private var header: some View {
        HStack {
            VStack(alignment: .leading, spacing: 4) {
                Text("Memory Monitor").font(.largeTitle.bold()).foregroundStyle(Color.textPrimary)
                Text("Live memory pressure, swap activity, and process usage")
                    .font(.subheadline).foregroundStyle(Color.textSecondary)
            }
            Spacer()
            Button {
                portsManager.appendConsoleLog("[BeagleX] Requesting memory purge…")
                Task {
                    await portsManager.withOperationLog(
                        "Purge macOS memory caches from Memory Monitor",
                        operation: { await automationManager.purgeMemory(using: portsManager) },
                        failureMessage: { _ in
                            automationManager.statusMessage.hasPrefix("Memory purge failed")
                                ? automationManager.statusMessage
                                : nil
                        }
                    )
                }
            } label: {
                if automationManager.isPurgingMemory {
                    ProgressView().controlSize(.small)
                    Text("Purging…")
                } else {
                    Label("Purge Memory", systemImage: "arrow.down.to.line.compact")
                }
            }
            .buttonStyle(.themePrimary)
            .disabled(automationManager.isPurgingMemory || portsManager.state.isLoading)
        }
    }

    private var memoryCard: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Label("RAM", systemImage: "memorychip").font(.headline)
                Spacer()
                if let pressure = snapshot.memoryPressure {
                    Text("Pressure: \(pressure.title)")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(pressureColor)
                }
            }
            if let used = snapshot.memoryUsedBytes, let total = snapshot.memoryTotalBytes, let percent = snapshot.memoryUsedPercent {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text("\(Int(percent.rounded()))%")
                        .font(.system(size: 42, weight: .bold, design: .rounded))
                        .monospacedDigit()
                        .foregroundStyle(pressureColor)
                    Text("\(ByteCountFormatter.string(fromByteCount: Int64(used), countStyle: .memory)) of \(ByteCountFormatter.string(fromByteCount: Int64(total), countStyle: .memory)) used")
                        .foregroundStyle(Color.textSecondary)
                }
                ProgressView(value: percent, total: 100).tint(pressureColor)
                HStack {
                    Label("Available \(ByteCountFormatter.string(fromByteCount: Int64(snapshot.memoryFreeBytes ?? 0), countStyle: .memory))", systemImage: "checkmark.circle")
                    Spacer()
                    Label("Swap in \(rate(snapshot.swapInBytesPerSecond))", systemImage: "arrow.down.right")
                    Label("Swap out \(rate(snapshot.swapOutBytesPerSecond))", systemImage: "arrow.up.right")
                }
                .font(.caption.monospaced()).foregroundStyle(Color.textSecondary)
            } else {
                ProgressView("Collecting memory readings…")
            }
            Text(automationManager.statusMessage)
                .font(.caption).foregroundStyle(Color.textSecondary)
        }
        .padding(20)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var memoryHistory: some View {
        VStack(alignment: .leading, spacing: 12) {
            Label("Memory Pressure Timeline · 24 hours", systemImage: "chart.xyaxis.line")
                .font(.headline).foregroundStyle(Color.textPrimary)
            if automationManager.chartHistory.isEmpty {
                Text("The timeline fills as the monitor collects readings.")
                    .font(.subheadline).foregroundStyle(Color.textSecondary)
                    .frame(maxWidth: .infinity, minHeight: 130, alignment: .center)
            } else {
                Chart(automationManager.chartHistory) { point in
                    AreaMark(x: .value("Time", point.date), y: .value("RAM", point.usedPercent))
                        .foregroundStyle(Color.brandPrimary.opacity(0.12))
                    LineMark(x: .value("Time", point.date), y: .value("RAM", point.usedPercent))
                        .foregroundStyle(Color.brandPrimary)
                        .lineStyle(StrokeStyle(lineWidth: 2))
                }
                .chartYScale(domain: 0...100)
                .chartYAxis { AxisMarks(position: .leading) { value in AxisValueLabel { if let number = value.as(Int.self) { Text("\(number)%") } } } }
                .frame(height: 180)
            }
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var smartSuggestions: some View {
        let candidates = automationManager.liveProcesses.filter {
            $0.user == NSUserName()
                && $0.memoryBytes >= 400 * 1_024 * 1_024
                && $0.cpuPercent < 2
                && $0.elapsedSeconds >= 3_600
        }
        return VStack(alignment: .leading, spacing: 10) {
            Label("Smart Kill Suggestions", systemImage: "lightbulb")
                .font(.headline).foregroundStyle(Color.textPrimary)
            if candidates.isEmpty {
                Text("No idle, high-memory processes are suggested right now.")
                    .font(.subheadline).foregroundStyle(Color.textSecondary)
            } else {
                ForEach(candidates.prefix(5)) { process in
                    processRow(process, suggested: true)
                }
            }
            Text("Suggestions use memory and current CPU activity. Review each process before stopping it.")
                .font(.caption).foregroundStyle(Color.textTertiary)
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var processList: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Label("Top Processes", systemImage: "list.number").font(.headline)
                Spacer()
                if isStoppingProcess {
                    ProgressView().controlSize(.small)
                    Text("Stopping process…").font(.caption).foregroundStyle(Color.textSecondary)
                } else {
                    Text("Updates every 5 seconds").font(.caption).foregroundStyle(Color.textTertiary)
                }
            }
            ForEach(automationManager.liveProcesses) { process in processRow(process, suggested: false) }
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private func processRow(_ process: OSXStatsProcess, suggested: Bool) -> some View {
        HStack(spacing: 12) {
            Text(String(process.pid)).font(.caption.monospaced()).foregroundStyle(Color.textTertiary).frame(width: 55, alignment: .trailing)
            Text(process.name).font(.subheadline).foregroundStyle(Color.textPrimary).lineLimit(1).truncationMode(.middle)
            Spacer()
            Text(ByteCountFormatter.string(fromByteCount: Int64(process.memoryBytes), countStyle: .memory))
                .font(.caption.monospaced()).foregroundStyle(Color.textSecondary)
            Text(String(format: "%.1f%% CPU", process.cpuPercent)).font(.caption.monospaced()).foregroundStyle(Color.textSecondary)
            if suggested {
                Button("Stop…") { processToStop = process }
                    .buttonStyle(.themeSecondary)
                    .disabled(isStoppingProcess)
            }
        }
        .padding(.vertical, 6)
    }

    private var pressureColor: Color {
        switch snapshot.memoryPressure {
        case .critical: Color.statusError
        case .warning: Color.statusWarning
        case .normal, .none: Color.statusSuccess
        }
    }

    private func rate(_ bytesPerSecond: Double?) -> String {
        guard let bytesPerSecond else { return "--" }
        return ByteCountFormatter.string(fromByteCount: Int64(bytesPerSecond), countStyle: .memory) + "/s"
    }

    private func stopSelectedProcess() {
        guard let process = processToStop else { return }
        processToStop = nil
        isStoppingProcess = true
        Task {
            defer { isStoppingProcess = false }
            do {
                try await portsManager.withOperationLog(
                    "Stop process \(process.name) (PID \(process.pid))"
                ) {
                    try await BeagleXProcessActionService().terminate(pid: process.pid)
                }
                portsManager.appendConsoleLog("[BeagleX] Sent SIGTERM to \(process.name) (PID \(process.pid)).")
                automationManager.recordAction("Stop Process", target: process.name, detail: "Sent SIGTERM to PID \(process.pid).")
            } catch {
                actionError = error.localizedDescription
            }
        }
    }
}
