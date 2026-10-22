import AppKit
import SwiftUI

struct BeagleXLargeFilesView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @EnvironmentObject private var automationManager: BeagleXAutomationManager
    @State private var folders: [URL] = []
    @State private var minimumGigabytes = 1.0
    @State private var minimumDuplicateGigabytes = 0.001
    @State private var files: [BeagleXLargeFile] = []
    @State private var duplicates: [BeagleXDuplicateGroup] = []
    @State private var selectedPaths = Set<String>()
    @State private var mode = ScanMode.largeFiles
    @State private var isScanning = false
    @State private var showingConfirmation = false
    @State private var errorMessage: String?

    private enum ScanMode: String, CaseIterable { case largeFiles = "Large Files"; case duplicates = "Duplicates" }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                header
                scopeCard
                Picker("Scan Type", selection: $mode) {
                    ForEach(ScanMode.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                }
                .pickerStyle(.segmented)
                resultList
            }
            .frame(maxWidth: 1050, alignment: .leading)
            .padding(24)
            .frame(maxWidth: .infinity, alignment: .top)
        }
        .background(Color.surfacePrimary)
        .confirmationDialog("Move selected files to Trash?", isPresented: $showingConfirmation, titleVisibility: .visible) {
            Button("Move \(selectedPaths.count) File(s) to Trash", role: .destructive) { moveSelectedToTrash() }
            Button("Cancel", role: .cancel) { }
        }
        .alert("Disk Scan Failed", isPresented: Binding(get: { errorMessage != nil }, set: { if !$0 { errorMessage = nil } })) {
            Button("OK", role: .cancel) { errorMessage = nil }
        } message: { Text(errorMessage ?? "") }
    }

    private var header: some View {
        HStack {
            VStack(alignment: .leading, spacing: 4) {
                Text("Large Files & Duplicates").font(.largeTitle.bold()).foregroundStyle(Color.textPrimary)
                Text("Choose folders to scan. Results stay on this Mac.").font(.subheadline).foregroundStyle(Color.textSecondary)
            }
            Spacer()
            Button { selectFolders() } label: { Label("Choose Folders…", systemImage: "folder.badge.plus") }
                .buttonStyle(.themeSecondary)
            Button { Task { await scan() } } label: {
                if isScanning { ProgressView().controlSize(.small); Text("Scanning…") }
                else { Label("Scan", systemImage: "magnifyingglass") }
            }
            .buttonStyle(.themePrimary)
            .disabled(folders.isEmpty || isScanning)
        }
    }

    private var scopeCard: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Minimum file size").font(.subheadline.weight(.medium))
                Spacer()
                Text("\(mode == .largeFiles ? minimumGigabytes : minimumDuplicateGigabytes, specifier: "%.3f") GB").font(.caption.monospaced()).foregroundStyle(Color.textSecondary)
            }
            Slider(value: activeMinimum, in: 0.001...20)
            if folders.isEmpty {
                Text("No scan folders selected.").font(.caption).foregroundStyle(Color.textTertiary)
            } else {
                ForEach(folders, id: \.path) { folder in Label(folder.path, systemImage: "folder").font(.caption).lineLimit(1) }
            }
        }
        .padding(16)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    @ViewBuilder
    private var resultList: some View {
        VStack(alignment: .leading, spacing: 0) {
            if mode == .largeFiles {
                if files.isEmpty {
                    Text(isScanning ? "Scanning selected folders…" : "Large-file results will appear here.")
                        .font(.subheadline).foregroundStyle(Color.textSecondary).padding(18)
                }
                ForEach(files) { file in fileRow(file) }
            } else {
                if duplicates.isEmpty {
                    Text(isScanning ? "Hashing matching files…" : "Duplicate groups will appear here.")
                        .font(.subheadline).foregroundStyle(Color.textSecondary).padding(18)
                }
                ForEach(duplicates) { group in
                    VStack(alignment: .leading, spacing: 8) {
                        Text("\(group.files.count) copies · \(formatBytes(group.reclaimableBytes)) reclaimable")
                            .font(.subheadline.weight(.semibold)).foregroundStyle(Color.textPrimary)
                        ForEach(group.files) { file in fileRow(file) }
                    }
                    .padding(12)
                    Divider()
                }
            }
        }
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private func fileRow(_ file: BeagleXLargeFile) -> some View {
        HStack(spacing: 10) {
            Toggle(isOn: Binding(
                get: { selectedPaths.contains(file.path) },
                set: { if $0 { selectedPaths.insert(file.path) } else { selectedPaths.remove(file.path) } }
            )) { EmptyView() }.labelsHidden()
            VStack(alignment: .leading, spacing: 3) {
                Text(file.name).font(.subheadline).foregroundStyle(Color.textPrimary)
                Text(file.path).font(.system(.caption2, design: .monospaced)).foregroundStyle(Color.textTertiary).lineLimit(1)
            }
            Spacer()
            Text(formatBytes(file.sizeBytes)).font(.caption.monospaced()).foregroundStyle(Color.textSecondary)
        }
        .padding(12)
    }

    private func selectFolders() {
        let panel = NSOpenPanel()
        panel.title = "Select Folders to Scan"
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.allowsMultipleSelection = true
        guard panel.runModal() == .OK else { return }
        folders = Array(Set(folders + panel.urls)).sorted { $0.path < $1.path }
    }

    private func scan() async {
        isScanning = true
        selectedPaths.removeAll()
        let scanner = BeagleXDiskScanner()
        let minimumBytes = Int64((mode == .largeFiles ? minimumGigabytes : minimumDuplicateGigabytes) * 1_073_741_824)
        if mode == .largeFiles {
            files = await scanner.largeFiles(in: folders, minimumBytes: minimumBytes)
        } else {
            duplicates = await scanner.duplicates(in: folders, minimumBytes: minimumBytes)
        }
        isScanning = false
    }

    private func moveSelectedToTrash() {
        let service = BeagleXDiskScanner()
        let selected = (mode == .largeFiles ? files : duplicates.flatMap(\.files)).filter { selectedPaths.contains($0.path) }
        var errors: [String] = []
        for file in selected {
            do { try service.moveToTrash(file) }
            catch { errors.append("\(file.path): \(error.localizedDescription)") }
        }
        portsManager.appendConsoleLog("[BeagleX] Moved \(selected.count - errors.count) disk item(s) to Trash.")
        automationManager.recordAction(mode == .largeFiles ? "Remove Large Files" : "Remove Duplicate Files", target: "Selected files", detail: "Moved \(selected.count - errors.count) item(s) to Trash.")
        selectedPaths.removeAll()
        if !errors.isEmpty { errorMessage = errors.joined(separator: "\n") }
        Task { await scan() }
    }

    private func formatBytes(_ value: Int64) -> String {
        ByteCountFormatter.string(fromByteCount: value, countStyle: .file)
    }

    private var activeMinimum: Binding<Double> {
        Binding(
            get: { mode == .largeFiles ? minimumGigabytes : minimumDuplicateGigabytes },
            set: { if mode == .largeFiles { minimumGigabytes = $0 } else { minimumDuplicateGigabytes = $0 } }
        )
    }
}
