import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct OSXMotrixView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @EnvironmentObject private var manager: OSXMotrixManager
    @State private var sourceInput = ""

    private var isBusy: Bool {
        manager.isStarting || manager.isRefreshing || portsManager.state.isLoading
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                header
                downloadControls
                engineStatus
                taskList
            }
            .frame(maxWidth: 1050, alignment: .leading)
            .padding(24)
            .frame(maxWidth: .infinity, alignment: .top)
        }
        .background(Color.surfacePrimary)
        .navigationTitle(Text(ApplicationLanguage.localizedString("OSXMotrix")))
        .onAppear {
            Task { await manager.start(using: portsManager) }
        }
        .alert("OSXMotrix", isPresented: Binding(
            get: { manager.operationError != nil },
            set: { if !$0 { manager.clearOperationError() } }
        )) {
            Button("OK", role: .cancel) { manager.clearOperationError() }
        } message: {
            Text(ApplicationLanguage.localizedString(manager.operationError ?? ""))
        }
    }

    private var header: some View {
        HStack(spacing: 14) {
            Image(systemName: "arrow.down.circle.fill")
                .font(.system(size: 30))
                .foregroundStyle(Color.brandPrimary)
                .frame(width: 56, height: 56)
                .background(Color.brandPrimary.opacity(0.12), in: RoundedRectangle(cornerRadius: 14))

            VStack(alignment: .leading, spacing: 4) {
                Text("OSXMotrix")
                    .font(.largeTitle.bold())
                    .foregroundStyle(Color.textPrimary)
                Text("Manage HTTP, FTP, BitTorrent, and magnet downloads with aria2.")
                    .font(.subheadline)
                    .foregroundStyle(Color.textSecondary)
            }
            Spacer()
            if isBusy {
                ProgressView().controlSize(.small)
            }
            if !manager.isEngineRunning {
                Button {
                    Task { await manager.start(using: portsManager) }
                } label: {
                    Label("Start aria2", systemImage: "arrow.clockwise")
                }
                .buttonStyle(.themeSecondary)
                .disabled(isBusy)
            }
        }
    }

    private var downloadControls: some View {
        VStack(alignment: .leading, spacing: 14) {
            Label("Add Download", systemImage: "link")
                .font(.headline)
                .foregroundStyle(Color.textPrimary)

            HStack(spacing: 10) {
                TextField("Paste an HTTP, HTTPS, FTP, or magnet link", text: $sourceInput)
                    .textFieldStyle(.roundedBorder)
                    .onSubmit(addLink)

                Button(action: addLink) {
                    Label("Add Link", systemImage: "plus")
                }
                .buttonStyle(.themePrimary)
                .disabled(isBusy || !manager.isEngineRunning || sourceInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)

                Button(action: chooseTorrentFile) {
                    Label("Torrent File…", systemImage: "doc.badge.plus")
                }
                .buttonStyle(.themeSecondary)
                .disabled(isBusy || manager.isRefreshing || !manager.isEngineRunning)
            }

            HStack(spacing: 10) {
                Image(systemName: "folder")
                    .foregroundStyle(Color.textSecondary)
                Text(manager.downloadDirectoryPath)
                    .font(.system(.caption, design: .monospaced))
                    .foregroundStyle(Color.textSecondary)
                    .textSelection(.enabled)
                    .lineLimit(1)
                    .truncationMode(.middle)
                Spacer()
                Button("Choose Folder…", action: chooseDownloadDirectory)
                    .buttonStyle(.themeSecondary)
                    .disabled(isBusy)
            }
        }
        .padding(18)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var engineStatus: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                Circle()
                    .fill(manager.isEngineRunning ? Color.statusSuccess : Color.statusWarning)
                    .frame(width: 9, height: 9)
                Text(manager.isEngineRunning ? "aria2 engine running" : "aria2 engine unavailable")
                    .font(.headline)
                    .foregroundStyle(Color.textPrimary)
                Spacer()
                Text("↓ \(formattedSpeed(manager.totalDownloadSpeed))   ↑ \(formattedSpeed(manager.totalUploadSpeed))")
                    .font(.system(.caption, design: .monospaced))
                    .foregroundStyle(Color.textSecondary)
            }

            if let engineError = manager.engineError {
                Text(ApplicationLanguage.localizedString(engineError))
                    .font(.subheadline)
                    .foregroundStyle(Color.statusWarning)
                    .textSelection(.enabled)
                HStack(spacing: 12) {
                    if portsManager.isMacPortsInstalled {
                        Button("Install aria2 with MacPorts") {
                            Task {
                                await portsManager.installPort(Port(name: "aria2"))
                                await manager.start(using: portsManager)
                            }
                        }
                        .buttonStyle(.themeSecondary)
                        .disabled(portsManager.state.isLoading)
                    }
                    Link("aria2 project", destination: URL(string: "https://aria2.github.io/")!)
                }
            }

            Text("aria2 RPC is bound to localhost and protected by a per-user secret. The engine is installed separately and is not bundled with OSXUtility.")
                .font(.caption)
                .foregroundStyle(Color.textTertiary)
                .textSelection(.enabled)
        }
        .padding(18)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var taskList: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Label("Downloads", systemImage: "arrow.down.doc")
                    .font(.headline)
                    .foregroundStyle(Color.textPrimary)
                Spacer()
                Text("\(manager.tasks.count) tasks")
                    .font(.caption)
                    .foregroundStyle(Color.textSecondary)
                Button {
                    perform("OSXMotrix refresh download list") {
                        await manager.start(using: portsManager)
                    }
                } label: {
                    Image(systemName: "arrow.clockwise")
                }
                .buttonStyle(.themeSecondary)
                .disabled(isBusy || manager.isRefreshing || !manager.isEngineRunning)
            }
            .padding(16)

            if manager.tasks.isEmpty {
                ContentUnavailableView(
                    "No Downloads",
                    systemImage: "arrow.down.circle",
                    description: Text(manager.isEngineRunning
                        ? "Add a link or torrent file to start downloading."
                        : "Start the aria2 engine to view and manage downloads.")
                )
                .padding(.vertical, 20)
            } else {
                VStack(spacing: 0) {
                    ForEach(manager.tasks) { task in
                        downloadRow(task)
                        if task.id != manager.tasks.last?.id {
                            Divider().overlay(Color.textTertiary.opacity(0.15))
                        }
                    }
                }
            }
        }
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private func downloadRow(_ task: OSXMotrixDownloadTask) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .top, spacing: 12) {
                Image(systemName: task.status == "complete" ? "checkmark.circle.fill" : "arrow.down.doc.fill")
                    .font(.title3)
                    .foregroundStyle(task.status == "complete" ? Color.statusSuccess : Color.brandPrimary)
                    .frame(width: 28)

                VStack(alignment: .leading, spacing: 5) {
                    Text(task.name)
                        .font(.headline)
                        .foregroundStyle(Color.textPrimary)
                        .lineLimit(1)
                        .textSelection(.enabled)
                    if !task.source.isEmpty {
                        Text(task.source)
                            .font(.system(.caption2, design: .monospaced))
                            .foregroundStyle(Color.textTertiary)
                            .lineLimit(1)
                            .truncationMode(.middle)
                            .textSelection(.enabled)
                    }
                    if let error = task.errorMessage, !error.isEmpty {
                        Text(ApplicationLanguage.localizedString(error))
                            .font(.caption)
                            .foregroundStyle(Color.statusWarning)
                            .lineLimit(2)
                    }
                }

                Spacer(minLength: 10)
                taskActions(task)
            }

            HStack(spacing: 12) {
                if let progress = task.progress {
                    ProgressView(value: progress)
                        .tint(task.status == "complete" ? Color.statusSuccess : Color.brandPrimary)
                    Text("\(Int(progress * 100))%")
                        .font(.system(.caption, design: .monospaced))
                        .foregroundStyle(Color.textSecondary)
                        .frame(width: 42, alignment: .trailing)
                } else if task.isActive {
                    ProgressView()
                        .controlSize(.small)
                    Text("Connecting")
                        .font(.caption)
                        .foregroundStyle(Color.textSecondary)
                    Spacer()
                } else {
                    ProgressView(value: task.status == "complete" ? 1 : 0)
                        .tint(Color.statusWarning)
                    Text(ApplicationLanguage.localizedString(taskStatus(task.status)))
                        .font(.caption)
                        .foregroundStyle(Color.textSecondary)
                        .frame(width: 70, alignment: .trailing)
                }

                Text("\(ByteCountFormatter.string(fromByteCount: task.completedLength, countStyle: .file)) / \(ByteCountFormatter.string(fromByteCount: task.totalLength, countStyle: .file))")
                    .font(.system(.caption, design: .monospaced))
                    .foregroundStyle(Color.textSecondary)
                if task.downloadSpeed > 0 {
                    Text("↓ \(formattedSpeed(task.downloadSpeed))")
                        .font(.system(.caption, design: .monospaced))
                        .foregroundStyle(Color.textSecondary)
                }
            }

            if !task.directory.isEmpty {
                Text(task.directory)
                    .font(.system(.caption2, design: .monospaced))
                    .foregroundStyle(Color.textTertiary)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 14)
    }

    @ViewBuilder
    private func taskActions(_ task: OSXMotrixDownloadTask) -> some View {
        HStack(spacing: 6) {
            if task.canPause {
                Button {
                    perform("OSXMotrix pause download \(task.id)") { try await manager.pause(task) }
                } label: {
                    Image(systemName: "pause.fill")
                }
                .help("Pause download")
                .buttonStyle(.themeSecondary)
            } else if task.canResume {
                Button {
                    perform("OSXMotrix resume download \(task.id)") { try await manager.resume(task) }
                } label: {
                    Image(systemName: "play.fill")
                }
                .help("Resume download")
                .buttonStyle(.themeSecondary)
            }

            if !task.directory.isEmpty {
                Button {
                    perform("OSXMotrix open download folder for \(task.id)") {
                        guard await SystemWorkspaceService.open(URL(fileURLWithPath: task.directory)) else {
                            throw URLError(.cannotOpenFile)
                        }
                    }
                } label: {
                    Image(systemName: "folder")
                }
                .help("Show download folder")
                .buttonStyle(.themeSecondary)
            }

            Button {
                perform("OSXMotrix remove download \(task.id)") { try await manager.remove(task) }
            } label: {
                Image(systemName: "trash")
            }
            .help("Remove task; downloaded files are kept")
            .buttonStyle(.themeSecondary)
        }
    }

    private func addLink() {
        let source = sourceInput
        perform(operationName(for: source), onSuccess: { _ in sourceInput = "" }) {
            try await manager.addLink(source)
        }
    }

    private func operationName(for source: String) -> String {
        guard let components = URLComponents(string: source),
              let scheme = components.scheme?.lowercased() else {
            return "OSXMotrix add download"
        }
        if scheme == "magnet" { return "OSXMotrix add BitTorrent magnet" }
        return "OSXMotrix add \(scheme.uppercased()) download from \(components.host ?? "unknown host")"
    }

    private func chooseDownloadDirectory() {
        portsManager.appendConsoleLog("[OSXMotrix] Opened the download folder picker.")
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = false
        panel.prompt = "Choose Download Folder"
        panel.begin { response in
            guard response == .OK, let url = panel.url else {
                portsManager.appendConsoleLog("[OSXMotrix] Download folder selection cancelled.")
                return
            }
            manager.chooseDownloadDirectory(url.path)
            portsManager.appendConsoleLog("[OSXMotrix] Download folder selection completed: \(url.path); it will be created and validated when the next download starts.")
        }
    }

    private func chooseTorrentFile() {
        portsManager.appendConsoleLog("[OSXMotrix] Opened the torrent file picker.")
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.allowedContentTypes = [UTType(filenameExtension: "torrent") ?? .data]
        panel.begin { response in
            guard response == .OK, let url = panel.url else {
                portsManager.appendConsoleLog("[OSXMotrix] Torrent file selection cancelled.")
                return
            }
            perform("OSXMotrix add torrent file \(url.lastPathComponent)") {
                try await manager.addTorrent(at: url)
            }
        }
    }

    private func perform<T>(
        _ operationName: String,
        onSuccess: @escaping (T) -> Void = { _ in },
        operation: @escaping () async throws -> T
    ) {
        Task { @MainActor in
            do {
                let value = try await portsManager.withOperationLog(operationName, operation: operation)
                onSuccess(value)
            } catch {
                manager.showOperationError(error)
            }
        }
    }

    private func taskStatus(_ status: String) -> String {
        switch status {
        case "active": return "Downloading"
        case "waiting": return "Waiting"
        case "paused": return "Paused"
        case "complete": return "Complete"
        case "error": return "Failed"
        case "removed": return "Removed"
        default: return status.capitalized
        }
    }

    private func formattedSpeed(_ bytesPerSecond: Int64) -> String {
        ByteCountFormatter.string(fromByteCount: max(0, bytesPerSecond), countStyle: .file) + "/s"
    }
}
