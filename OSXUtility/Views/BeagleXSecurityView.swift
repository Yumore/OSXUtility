import SwiftUI

struct BeagleXSecurityView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @EnvironmentObject private var automationManager: BeagleXAutomationManager
    @ObservedObject var scheduler: BeagleXSecurityScheduler
    @State private var selectedFinding: BeaglexFinding?
    @State private var operationError: String?
    @State private var isQuarantining = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                header
                scheduleCard
                findingsCard
            }
            .frame(maxWidth: 1000, alignment: .leading)
            .padding(24)
            .frame(maxWidth: .infinity, alignment: .top)
        }
        .background(Color.surfacePrimary)
        .alert("Move Finding to Trash?", isPresented: Binding(
            get: { selectedFinding != nil },
            set: { if !$0 { selectedFinding = nil } }
        )) {
            Button("Cancel", role: .cancel) { selectedFinding = nil }
            Button("Move to Trash", role: .destructive) { quarantineSelected() }
        } message: {
            Text("Move \(selectedFinding?.path ?? "this item") to the Trash for review.")
        }
        .alert("Security Scan Action Failed", isPresented: Binding(
            get: { operationError != nil },
            set: { if !$0 { operationError = nil } }
        )) {
            Button("OK", role: .cancel) { operationError = nil }
        } message: {
            Text(operationError ?? "")
        }
    }

    private var header: some View {
        HStack(spacing: 14) {
            VStack(alignment: .leading, spacing: 4) {
                Text("Security Scanner").font(.largeTitle.bold()).foregroundStyle(Color.textPrimary)
                Text("Offline malware, launch item, network, and permission checks")
                    .font(.subheadline).foregroundStyle(Color.textSecondary)
            }
            Spacer()
            Button {
                Task {
                    await scheduler.runScan(using: portsManager)
                    automationManager.recordAction("Security Scan", target: "Local security checks", detail: scheduler.statusMessage)
                }
            } label: {
                if scheduler.isScanning { ProgressView().controlSize(.small); Text("Scanning…") }
                else { Label("Scan Now", systemImage: "shield.checkered") }
            }
            .buttonStyle(.themePrimary)
            .disabled(scheduler.isScanning || portsManager.state.isLoading)
        }
    }

    private var scheduleCard: some View {
        HStack(alignment: .top, spacing: 14) {
            Image(systemName: "clock.badge.checkmark").foregroundStyle(Color.brandPrimary)
            VStack(alignment: .leading, spacing: 7) {
                Text("Scheduled Scans").font(.headline).foregroundStyle(Color.textPrimary)
                Text(scheduler.statusMessage).font(.subheadline).foregroundStyle(Color.textSecondary)
                if let date = scheduler.lastScanDate {
                    Text("Last scan: \(date.formatted(date: .abbreviated, time: .shortened))")
                        .font(.caption).foregroundStyle(Color.textTertiary)
                }
            }
            Spacer()
            Picker("Frequency", selection: $scheduler.schedule) {
                ForEach(BeagleXSecurityScheduler.Schedule.allCases) { schedule in
                    Text(schedule.rawValue).tag(schedule)
                }
            }
            .frame(width: 150)
            .help("Scheduled scans run while OSXUtility is open.")
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var findingsCard: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Label("Scan Findings", systemImage: "list.bullet.rectangle").font(.headline)
                Spacer()
                Text("\(scheduler.findings.count) item(s)").font(.caption).foregroundStyle(Color.textTertiary)
            }
            if scheduler.findings.isEmpty {
                Text(scheduler.isScanning ? "The scan is still running." : "Run a scan to review local security findings.")
                    .font(.subheadline).foregroundStyle(Color.textSecondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
            } else {
                ForEach(scheduler.findings) { finding in
                    VStack(alignment: .leading, spacing: 8) {
                        HStack(alignment: .top, spacing: 10) {
                            Image(systemName: finding.severity == .critical ? "exclamationmark.octagon.fill" : "exclamationmark.triangle.fill")
                                .foregroundStyle(finding.severity == .critical ? Color.statusError : Color.statusWarning)
                            VStack(alignment: .leading, spacing: 3) {
                                Text(finding.title).font(.subheadline.weight(.semibold)).foregroundStyle(Color.textPrimary)
                                Text(finding.detail).font(.caption).foregroundStyle(Color.textSecondary)
                                if let path = finding.path {
                                    Text(path).font(.system(.caption2, design: .monospaced)).textSelection(.enabled).foregroundStyle(Color.textTertiary)
                                }
                            }
                            Spacer()
                            if finding.category == .malware, finding.path != nil {
                                Button("Quarantine…") { selectedFinding = finding }
                                    .buttonStyle(.themeSecondary)
                                    .disabled(isQuarantining)
                            }
                        }
                        if finding.path != nil {
                            HStack {
                                Spacer()
                                Button("Show in Finder") {
                                    if let path = finding.path { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)]) }
                                }
                                .buttonStyle(.plain).font(.caption).foregroundStyle(Color.textSecondary)
                            }
                        }
                    }
                    .padding(12)
                    .background(Color.surfacePrimary, in: RoundedRectangle(cornerRadius: 10))
                }
            }
            Text("Unsigned items and path markers are review signals, not proof of malware. Verify each result before quarantining it.")
                .font(.caption).foregroundStyle(Color.textTertiary)
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private func quarantineSelected() {
        guard let selectedFinding else { return }
        self.selectedFinding = nil
        isQuarantining = true
        Task {
            defer { isQuarantining = false }
            do {
                try await BeagleXQuarantineService().moveToTrash(selectedFinding, using: portsManager)
                portsManager.appendConsoleLog("[BeagleX] Moved finding to Trash: \(selectedFinding.path ?? selectedFinding.title)")
                automationManager.recordAction("Quarantine Finding", target: selectedFinding.title, detail: selectedFinding.path ?? "Moved to Trash.")
            } catch {
                operationError = error.localizedDescription
            }
        }
    }
}
