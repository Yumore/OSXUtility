import Charts
import SwiftUI

struct BeagleXMemoryInsightsView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @ObservedObject var automationManager: BeagleXAutomationManager
    @State private var processToStop: OSXStatsProcess?
    @State private var showingStopConfirmation = false
    @State private var actionError: String?
    @State private var isStoppingProcess = false

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            memoryHistory
            smartSuggestions
        }
        .confirmationDialog(
            "Stop Process?",
            isPresented: $showingStopConfirmation,
            titleVisibility: .visible
        ) {
            Button("Cancel", role: .cancel) {
                showingStopConfirmation = false
                processToStop = nil
            }
            Button("Stop", role: .destructive) { stopSelectedProcess() }
        } message: {
            Text("Send a normal termination signal to \(processToStop?.name ?? "this process")? Unsaved work may be lost.")
        }
        .alert("Could Not Stop Process", isPresented: Binding(
            get: { actionError != nil },
            set: { if !$0 { actionError = nil } }
        )) {
            Button("OK", role: .cancel) { actionError = nil }
        } message: {
            Text(ApplicationLanguage.localizedString(actionError ?? ""))
        }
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
                    processRow(process)
                }
            }
            Text("Suggestions use memory and current CPU activity. Review each process before stopping it.")
                .font(.caption).foregroundStyle(Color.textTertiary)
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private func processRow(_ process: OSXStatsProcess) -> some View {
        HStack(spacing: 12) {
            Text(String(process.pid)).font(.caption.monospaced()).foregroundStyle(Color.textTertiary).frame(width: 55, alignment: .trailing)
            Text(process.name).font(.subheadline).foregroundStyle(Color.textPrimary).lineLimit(1).truncationMode(.middle)
            Spacer()
            Text(ByteCountFormatter.string(fromByteCount: Int64(process.memoryBytes), countStyle: .memory))
                .font(.caption.monospaced()).foregroundStyle(Color.textSecondary)
            Text(String(format: "%.1f%% CPU", process.cpuPercent)).font(.caption.monospaced()).foregroundStyle(Color.textSecondary)
            Button("Stop…") {
                processToStop = process
                showingStopConfirmation = true
            }
                .buttonStyle(.themeSecondary)
                .disabled(isStoppingProcess)
        }
        .padding(.vertical, 6)
    }

    private func stopSelectedProcess() {
        guard let process = processToStop else { return }
        showingStopConfirmation = false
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
