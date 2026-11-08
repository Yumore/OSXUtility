import SwiftUI

struct BeagleXSecurityView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @EnvironmentObject private var automationManager: BeagleXAutomationManager
    @ObservedObject var scheduler: BeagleXSecurityScheduler
    @State private var selectedFinding: BeaglexFinding?
    @State private var operationError: String?
    @State private var isQuarantining = false

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            header
            scheduleCard
            findingsCard
        }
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
            Text(ApplicationLanguage.localizedString(operationError ?? ""))
        }
    }

    private var header: some View {
        HStack(spacing: 14) {
            VStack(alignment: .leading, spacing: 4) {
                Text("Security Scanner").font(.largeTitle.bold()).foregroundStyle(Color.textPrimary)
                Text("Local malware, hidden-process, startup, service, Hosts, and driver checks")
                    .font(.subheadline).foregroundStyle(Color.textSecondary)
            }
            Spacer()
            Button {
                Task {
                    await portsManager.withOperationLog("Run local security and rootkit scan") {
                        await scheduler.runScan(using: portsManager)
                    }
                    for finding in scheduler.findings {
                        let path = finding.path.map { " · \($0)" } ?? ""
                        portsManager.appendConsoleLog(
                            "[BeagleX] Finding: \(finding.severity.title) · \(finding.category.title) · \(finding.title) · \(finding.detail)\(path)"
                        )
                    }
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
                Text(ApplicationLanguage.localizedString(scheduler.statusMessage)).font(.subheadline).foregroundStyle(Color.textSecondary)
                Text("Schedule: \(scheduler.schedule.rawValue)")
                    .font(.caption).foregroundStyle(Color.textTertiary)
                if let date = scheduler.lastScanDate {
                    Text("Last scan: \(date.formatted(date: .abbreviated, time: .shortened))")
                        .font(.caption).foregroundStyle(Color.textTertiary)
                }
            }
            Spacer()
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
                            Image(systemName: severityIcon(for: finding.severity))
                                .foregroundStyle(severityColor(for: finding.severity))
                            VStack(alignment: .leading, spacing: 3) {
                                Label(finding.category.title, systemImage: finding.category.icon)
                                    .font(.caption2.weight(.medium))
                                    .foregroundStyle(Color.textTertiary)
                                Text(ApplicationLanguage.localizedString(finding.title)).font(.subheadline.weight(.semibold)).foregroundStyle(Color.textPrimary)
                                Text(ApplicationLanguage.localizedString(finding.detail)).font(.caption).foregroundStyle(Color.textSecondary)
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
                                    if let path = finding.path {
                                        let url = URL(fileURLWithPath: path)
                                        Task {
                                            await portsManager.withOperationLog("Reveal security finding in Finder", operation: {
                                                await SystemWorkspaceService.reveal(url)
                                            })
                                        }
                                    }
                                }
                                .buttonStyle(.plain).font(.caption).foregroundStyle(Color.textSecondary)
                            }
                        }
                    }
                    .padding(12)
                    .background(Color.surfacePrimary, in: RoundedRectangle(cornerRadius: 10))
                }
            }
            Text("Process-list differences, unsigned files, custom Hosts mappings, and third-party extensions are review signals, not proof of malware. System-wide visibility may be limited without administrator privileges.")
                .font(.caption).foregroundStyle(Color.textTertiary)
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private func severityIcon(for severity: BeaglexFinding.Severity) -> String {
        switch severity {
        case .critical: "exclamationmark.octagon.fill"
        case .warning: "exclamationmark.triangle.fill"
        case .info: "info.circle.fill"
        }
    }

    private func severityColor(for severity: BeaglexFinding.Severity) -> Color {
        switch severity {
        case .critical: Color.statusError
        case .warning: Color.statusWarning
        case .info: Color.textSecondary
        }
    }

    private func quarantineSelected() {
        guard let selectedFinding else { return }
        self.selectedFinding = nil
        isQuarantining = true
        Task {
            defer { isQuarantining = false }
            do {
                try await portsManager.withOperationLog(
                    "Move malware finding to Trash: \(selectedFinding.path ?? selectedFinding.title)"
                ) {
                    try await BeagleXQuarantineService().moveToTrash(selectedFinding, using: portsManager)
                }
                portsManager.appendConsoleLog("[BeagleX] Moved finding to Trash: \(selectedFinding.path ?? selectedFinding.title)")
                automationManager.recordAction("Quarantine Finding", target: selectedFinding.title, detail: selectedFinding.path ?? "Moved to Trash.")
            } catch {
                operationError = error.localizedDescription
            }
        }
    }
}
