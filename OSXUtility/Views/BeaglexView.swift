import SwiftUI

struct BeaglexView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @ObservedObject var beaglexManager: BeaglexManager
    @ObservedObject var clamAVManager: ClamAVManager
    var onOpenClamAV: () -> Void

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                header
                scanStatusCard

                if !beaglexManager.malwareScanMessage.isEmpty {
                    malwareScanCard
                }

                ForEach(BeaglexFinding.Category.allCases) { category in
                    categoryCard(category)
                }

                Text("Unsigned items and permission combinations are review signals, not proof of malware. Verify each result before taking action.")
                    .font(.caption)
                    .foregroundStyle(Color.textTertiary)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.top, 4)
            }
            .frame(maxWidth: 900, alignment: .leading)
            .padding(24)
            .frame(maxWidth: .infinity, alignment: .top)
        }
        .background(Color.surfacePrimary)
        .navigationTitle("OSXClam")
        .task {
            await clamAVManager.refreshStatus()
        }
    }

    private var header: some View {
        HStack(spacing: 14) {
            Image(systemName: "shield.lefthalf.filled")
                .font(.system(size: 30))
                .foregroundStyle(Color.brandPrimary)
                .frame(width: 56, height: 56)
                .background(Color.brandPrimary.opacity(0.12), in: RoundedRectangle(cornerRadius: 14))

            VStack(alignment: .leading, spacing: 4) {
                Text("OSXClam Security Scan")
                    .font(.largeTitle.bold())
                    .foregroundStyle(Color.textPrimary)
                Text("Local security checks inspired by BeagleX")
                    .font(.subheadline)
                    .foregroundStyle(Color.textSecondary)
            }

            Spacer()

            Button {
                Task { await runSecurityScan() }
            } label: {
                if beaglexManager.isScanning {
                    ProgressView()
                        .controlSize(.small)
                    Text("Scanning…")
                } else {
                    Label(beaglexManager.hasScanned ? "Scan Again" : "Scan Now", systemImage: "shield.checkered")
                }
            }
            .buttonStyle(.themePrimary)
            .disabled(
                beaglexManager.isScanning
                    || clamAVManager.isScanning
                    || clamAVManager.isUpdatingSignatures
                    || portsManager.state.isLoading
            )
        }
    }

    private var scanStatusCard: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                Image(systemName: beaglexManager.hasScanned ? "checkmark.shield.fill" : "info.circle.fill")
                    .foregroundStyle(beaglexManager.hasScanned ? Color.statusSuccess : Color.brandPrimary)
                VStack(alignment: .leading, spacing: 3) {
                    Text(beaglexManager.statusMessage)
                        .font(.headline)
                        .foregroundStyle(Color.textPrimary)
                    if let date = beaglexManager.lastScanDate {
                        Text("Last scan: \(date.formatted(date: .abbreviated, time: .shortened))")
                            .font(.caption)
                            .foregroundStyle(Color.textSecondary)
                    } else {
                        Text("Checks run locally on this Mac.")
                            .font(.caption)
                            .foregroundStyle(Color.textSecondary)
                    }
                }
                Spacer()
                if beaglexManager.isScanning {
                    ProgressView(value: beaglexManager.progress)
                        .frame(width: 120)
                }
            }

            if !beaglexManager.hasScanned && !beaglexManager.isScanning {
                Text("Scan common malware locations, launch items, active network processes, and sensitive app permissions.")
                    .font(.subheadline)
                    .foregroundStyle(Color.textSecondary)
            }
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var malwareScanCard: some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: "ladybug")
                .foregroundStyle(Color.statusWarning)
            VStack(alignment: .leading, spacing: 8) {
                Text(beaglexManager.malwareScanMessage)
                    .font(.subheadline)
                    .foregroundStyle(Color.textSecondary)
                    .fixedSize(horizontal: false, vertical: true)
                Button(action: onOpenClamAV) {
                    Label("Open ClamAV", systemImage: "arrow.right.circle")
                }
                .buttonStyle(.themeSecondary)
            }
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private func categoryCard(_ category: BeaglexFinding.Category) -> some View {
        let findings = beaglexManager.findings.filter { $0.category == category }
        return VStack(alignment: .leading, spacing: 12) {
            Label(category.title, systemImage: category.icon)
                .font(.headline)
                .foregroundStyle(Color.textPrimary)

            if findings.isEmpty {
                Text(beaglexManager.hasScanned ? "No findings in this category." : "Run a scan to check this category.")
                    .font(.subheadline)
                    .foregroundStyle(Color.textSecondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
            } else {
                ForEach(findings) { finding in
                    findingRow(finding)
                }
            }
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private func findingRow(_ finding: BeaglexFinding) -> some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: finding.severity == .critical ? "exclamationmark.octagon.fill" : "exclamationmark.triangle.fill")
                .foregroundStyle(color(for: finding.severity))
                .padding(.top, 2)
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 8) {
                    Text(finding.title)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(color(for: finding.severity))
                    Text(finding.severity.title.uppercased())
                        .font(.system(size: 9, weight: .bold))
                        .foregroundStyle(color(for: finding.severity))
                }
                Text(finding.detail)
                    .font(.caption)
                    .foregroundStyle(Color.textSecondary)
                    .textSelection(.enabled)
                if let path = finding.path {
                    Text(path)
                        .font(.system(.caption2, design: .monospaced))
                        .foregroundStyle(Color.textTertiary)
                        .textSelection(.enabled)
                }
                if finding.category == .permission,
                   finding.title == "Permission database is not readable" {
                    Button("Open Privacy & Security Settings") {
                        guard let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles") else {
                            return
                        }
                        NSWorkspace.shared.open(url)
                    }
                    .buttonStyle(.themeSecondary)
                }
            }
            Spacer(minLength: 8)
            if let path = finding.path {
                Button {
                    NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
                } label: {
                    Image(systemName: "folder")
                }
                .buttonStyle(.plain)
                .help("Show in Finder")
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.surfacePrimary, in: RoundedRectangle(cornerRadius: 10))
    }

    private func color(for severity: BeaglexFinding.Severity) -> Color {
        switch severity {
        case .info: return Color.brandPrimary
        case .warning: return Color.statusWarning
        case .critical: return Color.statusError
        }
    }

    private func runSecurityScan() async {
        portsManager.appendConsoleLog("[OSXClam] Starting local security scan…")
        await beaglexManager.scan(using: clamAVManager)
        portsManager.appendConsoleLog("[OSXClam] \(beaglexManager.statusMessage)")
        if !beaglexManager.malwareScanMessage.isEmpty {
            portsManager.appendConsoleLog("[OSXClam] \(beaglexManager.malwareScanMessage)")
        }
        if !clamAVManager.operationOutput.isEmpty {
            portsManager.appendConsoleLog("[OSXClam] ClamAV output:\n\(clamAVManager.operationOutput)")
        }
    }
}
