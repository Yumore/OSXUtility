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
    @State private var isMovingToTrash = false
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
                .disabled(isScanning || isMovingToTrash)
                .onChange(of: mode) { _, _ in selectedPaths.removeAll() }
                if !selectedPaths.isEmpty {
                    selectionActions
                }
                resultList
            }
            .frame(maxWidth: 1050, alignment: .leading)
            .padding(24)
            .frame(maxWidth: .infinity, alignment: .top)
        }
        .background(Color.surfacePrimary)
        .confirmationDialog("Move selected files to Trash?", isPresented: $showingConfirmation, titleVisibility: .visible) {
            Button("Move \(selectedPathsToMove.count) File(s) to Trash", role: .destructive) {
                Task { await moveSelectedToTrash() }
            }
            .disabled(selectedPathsToMove.isEmpty)
            Button("Cancel", role: .cancel) { }
        } message: {
            if protectedDuplicatePaths.isEmpty {
                Text("The selected files will be moved to Trash.")
            } else {
                Text("One copy will be kept for each duplicate group where every copy is selected.")
            }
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
                .disabled(isScanning || isMovingToTrash)
            Button { Task { await scan() } } label: {
                if isMovingToTrash { ProgressView().controlSize(.small); Text("Moving…") }
                else if isScanning { ProgressView().controlSize(.small); Text("Scanning…") }
                else { Label("Scan", systemImage: "magnifyingglass") }
            }
            .buttonStyle(.themePrimary)
            .disabled(folders.isEmpty || isScanning || isMovingToTrash)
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
                .disabled(isScanning || isMovingToTrash)
            if folders.isEmpty {
                Text("No scan folders selected.").font(.caption).foregroundStyle(Color.textTertiary)
            } else {
                ForEach(folders, id: \.path) { folder in Label(folder.path, systemImage: "folder").font(.caption).lineLimit(1) }
            }
        }
        .padding(16)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var selectionActions: some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 3) {
                Text("\(selectedPaths.count) selected · \(selectedPathsToMove.count) will move to Trash")
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(Color.textPrimary)
                if !protectedDuplicatePaths.isEmpty {
                    Text("One copy will be kept for each fully selected duplicate group.")
                        .font(.caption)
                        .foregroundStyle(Color.textSecondary)
                }
            }
            Spacer()
            Button("Clear Selection") { selectedPaths.removeAll() }
                .buttonStyle(.themeSecondary)
                .disabled(isScanning || isMovingToTrash)
            Button {
                showingConfirmation = true
            } label: {
                Label("Move to Trash…", systemImage: "trash")
            }
            .buttonStyle(.themePrimary)
            .disabled(selectedPathsToMove.isEmpty || isScanning || isMovingToTrash)
        }
        .padding(14)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 12))
    }

    @ViewBuilder
    private var resultList: some View {
        VStack(alignment: .leading, spacing: 0) {
            if mode == .largeFiles {
                if files.isEmpty {
                    Text(isMovingToTrash ? "Moving selected files to Trash…" : (isScanning ? "Scanning selected folders…" : "Large-file results will appear here."))
                        .font(.subheadline).foregroundStyle(Color.textSecondary).padding(18)
                }
                ForEach(files) { file in fileRow(file) }
            } else {
                if duplicates.isEmpty {
                    Text(isMovingToTrash ? "Moving selected files to Trash…" : (isScanning ? "Hashing matching files…" : "Duplicate groups will appear here."))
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
        guard !isScanning, !isMovingToTrash else { return }
        isScanning = true
        selectedPaths.removeAll()
        let scanner = BeagleXDiskScanner()
        let scanMode = mode
        let scanFolders = folders
        let minimumGigabytes = mode == .largeFiles ? minimumGigabytes : minimumDuplicateGigabytes
        let minimumBytes = Int64(minimumGigabytes * 1_073_741_824)
        await portsManager.withOperationLog(
            "Scan \(scanMode == .largeFiles ? "large files" : "duplicate files") in \(scanFolders.count) folder(s), minimum \(String(format: "%.3f", minimumGigabytes)) GB"
        ) {
            if scanMode == .largeFiles {
                files = await scanner.largeFiles(in: scanFolders, minimumBytes: minimumBytes)
                portsManager.appendConsoleLog("[BeagleX] Large-file scan found \(files.count) file(s).")
            } else {
                duplicates = await scanner.duplicates(in: scanFolders, minimumBytes: minimumBytes)
                portsManager.appendConsoleLog("[BeagleX] Duplicate scan found \(duplicates.count) group(s).")
            }
        }
        isScanning = false
    }

    private func moveSelectedToTrash() async {
        guard !isMovingToTrash, !isScanning else { return }
        let service = BeagleXDiskScanner()
        let movablePaths = selectedPathsToMove
        let selected = (mode == .largeFiles ? files : duplicates.flatMap(\.files)).filter { movablePaths.contains($0.path) }
        guard !selected.isEmpty else { return }
        isMovingToTrash = true
        let operationName = "Move \(selected.count) selected disk item(s) to Trash"
        for path in protectedDuplicatePaths {
            portsManager.appendConsoleLog("[BeagleX] Reserved duplicate survivor before cleanup: \(path)")
        }
        let expectedDuplicateHashes: [String: String]
        if mode == .duplicates {
            expectedDuplicateHashes = Dictionary(
                duplicates.flatMap { group in group.files.map { ($0.path, group.hash) } },
                uniquingKeysWith: { first, _ in first }
            )
        } else {
            expectedDuplicateHashes = [:]
        }
        let protectedDuplicateFiles = duplicates.flatMap(\.files).filter {
            protectedDuplicatePaths.contains($0.path)
        }
        let result = await portsManager.withOperationLog(
            operationName,
            operation: {
                await service.moveToTrash(
                    selected,
                    expectedDuplicateHashes: expectedDuplicateHashes,
                    protectedDuplicateFiles: protectedDuplicateFiles
                )
            },
            failureMessage: { result in
                result.failures.isEmpty ? nil : "\(result.failures.count) item(s) could not be moved."
            }
        )
        for path in result.movedPaths {
            portsManager.appendConsoleLog("[BeagleX] Moved to Trash: \(path)")
        }
        for failure in result.failures {
            portsManager.appendConsoleLog("[BeagleX] Failed to move to Trash: \(failure)")
        }
        portsManager.appendConsoleLog("[BeagleX] Moved \(result.movedPaths.count) of \(selected.count) disk item(s) to Trash.")
        automationManager.recordAction(
            mode == .largeFiles ? "Remove Large Files" : "Remove Duplicate Files",
            target: "Selected files",
            detail: "Moved \(result.movedPaths.count) of \(selected.count) item(s) to Trash."
        )
        selectedPaths.removeAll()
        isMovingToTrash = false
        if !result.failures.isEmpty { errorMessage = result.failures.joined(separator: "\n") }
        await scan()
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

    private var protectedDuplicatePaths: Set<String> {
        guard mode == .duplicates else { return [] }
        return Set(duplicates.compactMap { group in
            guard group.files.count > 1,
                  group.files.allSatisfy({ selectedPaths.contains($0.path) }) else {
                return nil
            }
            return group.files.map(\.path).min()
        })
    }

    private var selectedPathsToMove: Set<String> {
        selectedPaths.subtracting(protectedDuplicatePaths)
    }
}
