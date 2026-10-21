import SwiftUI

struct ClamAVView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @ObservedObject var clamAVManager: ClamAVManager
    @State private var isInstalling = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                header
                engineCard

                if clamAVManager.isInstalled {
                    signaturesCard
                    scanCard
                } else {
                    installationCard
                }

                if clamAVManager.resultMessage != nil || !clamAVManager.operationOutput.isEmpty || clamAVManager.operationError != nil {
                    reportCard
                }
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
        .onChange(of: clamAVManager.isUpdatingSignatures) { _, isUpdating in
            if isUpdating {
                appendClamAVLog("Updating virus signatures...")
            }
        }
        .onChange(of: clamAVManager.isScanning) { _, isScanning in
            if isScanning {
                appendClamAVLog("Starting scan...")
            }
        }
        .onChange(of: clamAVManager.operationOutput) { _, output in
            guard !output.isEmpty else { return }
            appendClamAVLog("Execution output:\n\(output)")
        }
        .onChange(of: clamAVManager.operationError) { _, error in
            guard let error else { return }
            appendClamAVLog("Error: \(error)")
        }
        .onChange(of: clamAVManager.resultMessage) { _, message in
            guard let message else { return }
            appendClamAVLog(message)
        }
    }

    private var header: some View {
        HStack(spacing: 14) {
            Image(systemName: "cross.case.fill")
                .font(.system(size: 30))
                .foregroundStyle(Color.brandPrimary)
                .frame(width: 56, height: 56)
                .background(Color.brandPrimary.opacity(0.12), in: RoundedRectangle(cornerRadius: 14))

            VStack(alignment: .leading, spacing: 4) {
                Text("ClamAV Scanner")
                    .font(.largeTitle.bold())
                    .foregroundStyle(Color.textPrimary)
                Text("On-demand malware scanning")
                    .font(.subheadline)
                    .foregroundStyle(Color.textSecondary)
            }

            Spacer()

            Button {
                Task { await clamAVManager.refreshStatus() }
            } label: {
                Label("Refresh", systemImage: "arrow.clockwise")
            }
            .buttonStyle(.themeSecondary)
            .disabled(clamAVManager.isRefreshing || clamAVManager.isScanning || clamAVManager.isUpdatingSignatures)
        }
    }

    private var engineCard: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Label("Scanner", systemImage: clamAVManager.isInstalled ? "checkmark.shield.fill" : "shield.slash")
                    .font(.headline)
                    .foregroundStyle(Color.textPrimary)
                Spacer()
                Text(clamAVManager.isInstalled ? "Installed" : "Not Installed")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(clamAVManager.isInstalled ? Color.statusSuccess : Color.statusWarning)
            }

            if let version = clamAVManager.scannerVersion {
                Text(version)
                    .font(.system(.caption, design: .monospaced))
                    .foregroundStyle(Color.textSecondary)
            }

            if let path = clamAVManager.scannerPath {
                Text(path)
                    .font(.caption.monospaced())
                    .foregroundStyle(Color.textTertiary)
                    .textSelection(.enabled)
            } else if clamAVManager.isRefreshing {
                ProgressView("Checking for ClamAV…")
                    .font(.caption)
            }
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var installationCard: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("ClamAV is not installed")
                .font(.headline)
                .foregroundStyle(Color.textPrimary)
            Text("Install the ClamAV engine with MacPorts to enable signature updates and manual scans.")
                .font(.subheadline)
                .foregroundStyle(Color.textSecondary)

            Button {
                installClamAV()
            } label: {
                if isInstalling || portsManager.state.isLoading {
                    ProgressView()
                        .controlSize(.small)
                    Text("Installing ClamAV…")
                } else {
                    Label("Install ClamAV with MacPorts", systemImage: "arrow.down.circle.fill")
                }
            }
            .buttonStyle(.themePrimary)
            .disabled(isInstalling || portsManager.state.isLoading || !portsManager.isMacPortsInstalled)
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var signaturesCard: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Label("Virus Signatures", systemImage: "externaldrive.badge.checkmark")
                    .font(.headline)
                    .foregroundStyle(Color.textPrimary)
                Spacer()
                if clamAVManager.hasSignatures {
                    Text("Ready")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(Color.statusSuccess)
                } else {
                    Text("Not Downloaded")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(Color.statusWarning)
                }
            }

            if let path = clamAVManager.signatureDatabasePath {
                Text(path.path)
                    .font(.caption.monospaced())
                    .foregroundStyle(Color.textTertiary)
                    .textSelection(.enabled)
                if let updatedAt = clamAVManager.signatureDatabaseUpdatedAt {
                    Text("Database files modified \(updatedAt.formatted(date: .abbreviated, time: .shortened))")
                        .font(.caption)
                        .foregroundStyle(Color.textSecondary)
                }
            } else {
                Text("Download the official virus database before running a scan.")
                    .font(.subheadline)
                    .foregroundStyle(Color.textSecondary)
            }

            Button {
                Task { await clamAVManager.updateSignatures() }
            } label: {
                if clamAVManager.isUpdatingSignatures {
                    ProgressView()
                        .controlSize(.small)
                    Text("Updating signatures…")
                } else {
                    Label("Update Signatures", systemImage: "arrow.down.circle")
                }
            }
            .buttonStyle(.themeSecondary)
            .disabled(clamAVManager.isRefreshing || clamAVManager.isUpdatingSignatures || clamAVManager.isScanning || clamAVManager.updaterPath == nil)

            if clamAVManager.updaterPath == nil {
                Text("FreshClam was not found. Reinstall ClamAV to restore the signature updater.")
                    .font(.caption)
                    .foregroundStyle(Color.statusWarning)
            }
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var scanCard: some View {
        VStack(alignment: .leading, spacing: 14) {
            Label("Scan Files or Folders", systemImage: "magnifyingglass")
                .font(.headline)
                .foregroundStyle(Color.textPrimary)
            Text("Choose items to scan. Folder scans include their contents. ClamAV reports detections and does not delete or quarantine files.")
                .font(.subheadline)
                .foregroundStyle(Color.textSecondary)

            Button {
                chooseScanTargets()
            } label: {
                if clamAVManager.isScanning {
                    ProgressView()
                        .controlSize(.small)
                    Text("Scanning…")
                } else {
                    Label("Choose Files or Folders to Scan", systemImage: "folder.badge.magnifyingglass")
                }
            }
            .buttonStyle(.themePrimary)
            .disabled(clamAVManager.isRefreshing || clamAVManager.isScanning || clamAVManager.isUpdatingSignatures || !clamAVManager.hasSignatures)

            if !clamAVManager.hasSignatures {
                Text("Update signatures before scanning.")
                    .font(.caption)
                    .foregroundStyle(Color.statusWarning)
            }
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var reportCard: some View {
        VStack(alignment: .leading, spacing: 12) {
            if let resultMessage = clamAVManager.resultMessage {
                Text(resultMessage)
                    .font(.headline)
                    .foregroundStyle(Color.textPrimary)
            }
            if let error = clamAVManager.operationError {
                Text(error)
                    .font(.subheadline)
                    .foregroundStyle(Color.statusError)
            }
            if !clamAVManager.operationOutput.isEmpty {
                ScrollView {
                    Text(clamAVManager.operationOutput)
                        .font(.system(.caption, design: .monospaced))
                        .foregroundStyle(Color.textSecondary)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .frame(maxHeight: 240)
            }
        }
        .padding(18)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private func installClamAV() {
        guard !isInstalling else { return }
        isInstalling = true
        Task {
            await portsManager.installPort(Port(name: "clamav"))
            await clamAVManager.refreshStatus()
            isInstalling = false
        }
    }

    private func chooseScanTargets() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = true
        panel.canCreateDirectories = false
        panel.prompt = "Scan"

        guard panel.runModal() == .OK else { return }
        Task { await clamAVManager.scan(panel.urls) }
    }

    private func appendClamAVLog(_ message: String) {
        portsManager.appendConsoleLog("[OSXClam] ClamAV: \(message)")
    }
}
