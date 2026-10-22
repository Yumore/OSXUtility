import Charts
import SwiftUI

struct BeagleXAutomationView: View {
    @ObservedObject var automationManager: BeagleXAutomationManager
    @State private var selectedProcessName = ""

    private var processNames: [String] {
        Array(Set(automationManager.processHistory.map(\.name))).sorted()
    }

    private var visibleProcessName: String {
        processNames.contains(selectedProcessName) ? selectedProcessName : (processNames.first ?? "")
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                VStack(alignment: .leading, spacing: 5) {
                    Text("Smart Automation").font(.largeTitle.bold()).foregroundStyle(Color.textPrimary)
                    Text("Tune memory alerts and review the pressure history.").font(.subheadline).foregroundStyle(Color.textSecondary)
                }
                thresholdCard
                processHistory
                alertHistory
                actionHistory
            }
            .frame(maxWidth: 900, alignment: .leading)
            .padding(24)
            .frame(maxWidth: .infinity, alignment: .top)
        }
        .background(Color.surfacePrimary)
    }

    private var thresholdCard: some View {
        VStack(alignment: .leading, spacing: 16) {
            Label("Alert Thresholds", systemImage: "slider.horizontal.3").font(.headline)
            thresholdSlider("Warning", value: $automationManager.warningThreshold, range: 50...min(95, automationManager.criticalThreshold - 1))
            thresholdSlider("Critical", value: $automationManager.criticalThreshold, range: max(60, automationManager.warningThreshold + 1)...min(99, automationManager.emergencyThreshold - 1))
            thresholdSlider("Emergency", value: $automationManager.emergencyThreshold, range: max(70, automationManager.criticalThreshold + 1)...100)
            thresholdSlider("Warning hold time", value: $automationManager.warningHoldSeconds, range: 5...300, unit: " sec")
            thresholdSlider("Critical hold time", value: $automationManager.criticalHoldSeconds, range: 5...180, unit: " sec")
            thresholdSlider("Emergency hold time", value: $automationManager.emergencyHoldSeconds, range: 5...60, unit: " sec")
            Divider()
            Toggle("Automatically purge memory at Critical or Emergency", isOn: $automationManager.autoPurgeEnabled)
                .font(.subheadline)
            Text("Automatic purge is disabled by default. If enabled, the system administrator authorization dialog may appear and the action is limited by a five minute cooldown.")
                .font(.caption).foregroundStyle(Color.textTertiary)
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var alertHistory: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Label("Alert History", systemImage: "bell.badge").font(.headline)
                Spacer()
                Button("Clear") { automationManager.clearAlertHistory() }
                    .buttonStyle(.plain).foregroundStyle(Color.textSecondary)
                    .disabled(automationManager.alerts.isEmpty)
            }
            if automationManager.alerts.isEmpty {
                Text("Alerts appear here when memory thresholds remain exceeded.")
                    .font(.subheadline).foregroundStyle(Color.textSecondary)
            } else {
                ForEach(automationManager.alerts) { alert in
                    HStack(alignment: .top, spacing: 10) {
                        Image(systemName: "exclamationmark.triangle.fill")
                            .foregroundStyle(alert.level == .warning ? Color.statusWarning : Color.statusError)
                        VStack(alignment: .leading, spacing: 3) {
                            Text("\(alert.level.title) · \(alert.message)").font(.subheadline.weight(.medium))
                            Text(alert.date.formatted(date: .abbreviated, time: .shortened)).font(.caption).foregroundStyle(Color.textTertiary)
                        }
                        Spacer()
                    }
                    .padding(.vertical, 6)
                }
            }
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var processHistory: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Label("Process History", systemImage: "chart.xyaxis.line").font(.headline)
                Spacer()
                if !processNames.isEmpty {
                    Picker("Process", selection: Binding(
                        get: { visibleProcessName },
                        set: { selectedProcessName = $0 }
                    )) {
                        ForEach(processNames, id: \.self) { name in Text(name).tag(name) }
                    }
                    .frame(width: 200)
                }
            }
            let points = automationManager.processHistory.filter { $0.name == visibleProcessName }
            if points.isEmpty {
                Text("Process history starts after the monitor collects its first readings.")
                    .font(.subheadline).foregroundStyle(Color.textSecondary)
            } else {
                Chart(points) { point in
                    LineMark(
                        x: .value("Time", point.date),
                        y: .value("Memory", Double(point.memoryBytes) / 1_048_576)
                    )
                    .foregroundStyle(Color.brandAccent)
                }
                .chartYAxisLabel("Memory (MB)")
                .frame(height: 170)
            }
            Text("The monitor stores the top process readings locally for the last 24 hours.")
                .font(.caption).foregroundStyle(Color.textTertiary)
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var actionHistory: some View {
        VStack(alignment: .leading, spacing: 12) {
            Label("User Action History", systemImage: "clock.arrow.circlepath").font(.headline)
            if automationManager.actions.isEmpty {
                Text("Memory cleanup, process actions, scans, and file operations will appear here.")
                    .font(.subheadline).foregroundStyle(Color.textSecondary)
            } else {
                ForEach(automationManager.actions.prefix(40)) { event in
                    HStack(alignment: .top, spacing: 10) {
                        Image(systemName: "checkmark.circle").foregroundStyle(Color.statusSuccess)
                        VStack(alignment: .leading, spacing: 3) {
                            Text("\(event.action) · \(event.target)").font(.subheadline.weight(.medium))
                            Text(event.detail).font(.caption).foregroundStyle(Color.textSecondary)
                            Text(event.date.formatted(date: .abbreviated, time: .shortened))
                                .font(.caption2).foregroundStyle(Color.textTertiary)
                        }
                        Spacer()
                    }
                    .padding(.vertical, 5)
                }
            }
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private func thresholdSlider(_ title: String, value: Binding<Double>, range: ClosedRange<Double>, unit: String = "%") -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text(title).font(.subheadline)
                Spacer()
                Text("\(Int(value.wrappedValue))\(unit)").font(.caption.monospaced()).foregroundStyle(Color.textSecondary)
            }
            Slider(value: value, in: range, step: 1)
        }
    }
}
