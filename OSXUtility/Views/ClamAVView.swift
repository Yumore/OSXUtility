import SwiftUI

struct ClamAVView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @ObservedObject var clamAVManager: ClamAVManager
    @State private var isInstalling = false

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            statisticsCard

            if clamAVManager.resultMessage != nil || !clamAVManager.operationOutput.isEmpty || clamAVManager.operationError != nil {
                reportCard
            }
        }
        .task {
            await clamAVManager.refreshStatus()
        }
        .onChange(of: clamAVManager.isUpdatingSignatures) { _, isUpdating in
            if isUpdating {
                appendClamAVLog("Updating virus database...")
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

    private var statisticsCard: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Label("Statistics", systemImage: "chart.bar")
                    .font(.headline)
                    .foregroundStyle(Color.textPrimary)

                Spacer()

                Text(clamAVManager.isInstalled ? "ClamAV Ready" : "ClamAV Not Installed")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(clamAVManager.isInstalled ? Color.statusSuccess : Color.statusWarning)

                Button {
                    Task { await clamAVManager.refreshStatus() }
                } label: {
                    Image(systemName: "arrow.clockwise")
                }
                .buttonStyle(.themeSecondary)
                .help("Refresh ClamAV status")
                .disabled(clamAVManager.isRefreshing || isBusy)
            }

            if clamAVManager.isInstalled {
                HStack(alignment: .top, spacing: 16) {
                    statistic(label: "Scanner", value: clamAVManager.scannerVersion ?? "Version unavailable")
                    Divider().frame(height: 42)
                    statistic(
                        label: "Virus Database",
                        value: clamAVManager.hasSignatures ? "Ready" : "Not downloaded",
                        detail: clamAVManager.signatureDatabaseUpdatedAt.map {
                            "Updated \($0.formatted(date: .abbreviated, time: .shortened))"
                        } ?? clamAVManager.signatureDatabasePath?.path
                    )
                }

                if clamAVManager.updaterPath == nil {
                    Text("FreshClam was not found. Reinstall ClamAV to restore database updates.")
                        .font(.caption)
                        .foregroundStyle(Color.statusWarning)
                } else if !clamAVManager.hasSignatures {
                    Text("Update the virus database before scanning files or folders.")
                        .font(.caption)
                        .foregroundStyle(Color.statusWarning)
                }
            } else {
                Text("Install ClamAV to enable virus database updates and file or folder scans.")
                    .font(.subheadline)
                    .foregroundStyle(Color.textSecondary)

                Button {
                    installClamAV()
                } label: {
                    if isInstalling || portsManager.state.isLoading {
                        ProgressView().controlSize(.small)
                        Text("Installing ClamAV…")
                    } else {
                        Label("Install ClamAV with MacPorts", systemImage: "arrow.down.circle.fill")
                    }
                }
                .buttonStyle(.themeSecondary)
                .disabled(isInstalling || portsManager.state.isLoading || !portsManager.isMacPortsInstalled)

                if !portsManager.isMacPortsInstalled {
                    Text("Install MacPorts before installing ClamAV.")
                        .font(.caption)
                        .foregroundStyle(Color.textTertiary)
                }
            }

            HStack(spacing: 10) {
                Button {
                    Task { await clamAVManager.updateSignatures() }
                } label: {
                    if clamAVManager.isUpdatingSignatures {
                        ProgressView().controlSize(.small)
                        Text("Updating…")
                    } else {
                        Label("Update Virus Database", systemImage: "arrow.down.circle")
                    }
                }
                .buttonStyle(.themeSecondary)
                .disabled(clamAVManager.isRefreshing || isBusy || !clamAVManager.isInstalled || clamAVManager.updaterPath == nil)

                Button {
                    chooseScanTargets()
                } label: {
                    if clamAVManager.isScanning {
                        ProgressView().controlSize(.small)
                        Text("Scanning…")
                    } else {
                        Label("Choose Files or Folders", systemImage: "folder.badge.magnifyingglass")
                    }
                }
                .buttonStyle(.themePrimary)
                .disabled(clamAVManager.isRefreshing || isBusy || !clamAVManager.isInstalled || !clamAVManager.hasSignatures)
            }

            Text("Scans report detections only and do not delete or quarantine files.")
                .font(.caption)
                .foregroundStyle(Color.textTertiary)
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var reportCard: some View {
        VStack(alignment: .leading, spacing: 12) {
            if let resultMessage = clamAVManager.resultMessage {
                HStack {
                    Text(resultMessage)
                        .font(.headline)
                        .foregroundStyle(Color.textPrimary)
                    Spacer()
                    if !clamAVManager.detectedFiles.isEmpty {
                        Text("\(clamAVManager.detectedFiles.count) detection(s)")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(Color.statusError)
                    }
                }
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
                .frame(maxHeight: 200)
            }
        }
        .padding(18)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var isBusy: Bool {
        isInstalling || clamAVManager.isScanning || clamAVManager.isUpdatingSignatures
    }

    private func statistic(label: String, value: String, detail: String? = nil) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(label)
                .font(.caption)
                .foregroundStyle(Color.textTertiary)
            Text(value)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(Color.textPrimary)
                .lineLimit(1)
                .truncationMode(.middle)
            if let detail {
                Text(detail)
                    .font(.caption2)
                    .foregroundStyle(Color.textSecondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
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
