import SwiftUI

struct BeagleXCacheCleanerView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @EnvironmentObject private var automationManager: BeagleXAutomationManager
    @ObservedObject var manager: OSXClearManager
    @State private var selectedPaths = Set<String>()
    @State private var selectedFileType = "All Types"
    @State private var expandedFolders = Set<String>()
    @State private var fullySelectedFolders = Set<String>()
    @State private var folderSelectionGeneration = 0
    @State private var showingConfirmation = false
    @State private var errorMessage: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                header
                statusCard
                resultControls

                if manager.candidates.isEmpty {
                    emptyState
                } else if manager.isRefreshingPresentation {
                    ProgressView("Preparing results…")
                        .frame(maxWidth: .infinity, minHeight: 80)
                } else if manager.folderPaths.isEmpty {
                    Text("No files match this file type.")
                        .font(.subheadline)
                        .foregroundStyle(Color.textSecondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(18)
                        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
                } else {
                    folderList
                }

                if !manager.operationOutput.isEmpty {
                    outputCard
                }
            }
            .frame(maxWidth: 1000, alignment: .leading)
            .padding(24)
            .frame(maxWidth: .infinity, alignment: .top)
        }
        .background(Color.surfacePrimary)
        .confirmationDialog("Move selected files to Trash?", isPresented: $showingConfirmation, titleVisibility: .visible) {
            Button("Move \(selectedPaths.count) File(s) to Trash", role: .destructive) {
                cleanSelected()
            }
            Button("Cancel", role: .cancel) { }
        } message: {
            Text("Only the selected files will be moved to Trash. Nothing is cleaned automatically.")
        }
        .alert("Could Not Clean Selected Files", isPresented: Binding(
            get: { errorMessage != nil },
            set: { if !$0 { errorMessage = nil } }
        )) {
            Button("OK", role: .cancel) { errorMessage = nil }
        } message: {
            Text(ApplicationLanguage.localizedString(errorMessage ?? ""))
        }
        .onChange(of: manager.statusMessage) { _, message in
            portsManager.appendConsoleLog("[OSXClear] \(message)")
        }
        .onChange(of: manager.scanWarning) { _, warning in
            guard let warning else { return }
            portsManager.appendConsoleLog("[OSXClear] Warning: \(warning)")
        }
        .onChange(of: manager.moleSetupMessage) { _, message in
            portsManager.appendConsoleLog("[OSXClear] \(message)")
        }
        .onChange(of: selectedFileType) { _, _ in
            selectedPaths = []
            refreshFolderSelectionState()
            Task { await manager.refreshPresentation(for: selectedFileType) }
        }
        .onReceive(manager.$groupedItemsByFolder) { groups in
            refreshFolderSelectionState(using: groups)
        }
    }

    private var header: some View {
        HStack(spacing: 14) {
            Image(systemName: "sparkles")
                .font(.system(size: 30))
                .foregroundStyle(Color.brandPrimary)
                .frame(width: 56, height: 56)
                .background(Color.brandPrimary.opacity(0.12), in: RoundedRectangle(cornerRadius: 14))

            VStack(alignment: .leading, spacing: 4) {
                Text("OSXClear")
                    .font(.largeTitle.bold())
                    .foregroundStyle(Color.textPrimary)
                Text("Scan with Cache and Mole, review the merged files, then choose what to move to Trash.")
                    .font(.subheadline)
                    .foregroundStyle(Color.textSecondary)
            }

            Spacer()

            Button {
                startScan()
            } label: {
                if manager.isPreparingMole {
                    ProgressView().controlSize(.small)
                    Text("Preparing Mole…")
                } else if manager.isBusy {
                    ProgressView().controlSize(.small)
                    Text(scanProgressLabel)
                } else {
                    Label(manager.hasScannedThisSession ? "Rescan" : "Start Scan", systemImage: manager.hasScannedThisSession ? "arrow.clockwise" : "magnifyingglass")
                }
            }
            .buttonStyle(.themePrimary)
            .disabled(manager.isBusy)
        }
    }

    private var statusCard: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                if manager.isBusy {
                    ProgressView().controlSize(.small)
                } else if manager.scanState == .ready {
                    Image(systemName: "checkmark.circle.fill")
                        .foregroundStyle(Color.statusSuccess)
                } else {
                    Image(systemName: "circle.dashed")
                        .foregroundStyle(Color.textTertiary)
                }

                Text(ApplicationLanguage.localizedString(manager.statusMessage))
                    .font(.headline)
                    .foregroundStyle(Color.textPrimary)

                Spacer()

                if let lastScanDate = manager.lastScanDate {
                    Text(lastScanDate.formatted(date: .abbreviated, time: .shortened))
                        .font(.caption)
                        .foregroundStyle(Color.textTertiary)
                }
            }

            HStack(spacing: 10) {
                if manager.isPreparingMole {
                    ProgressView().controlSize(.small)
                } else {
                    Image(systemName: manager.moleSetupState == .ready ? "checkmark.circle.fill" : manager.moleSetupState == .failed ? "exclamationmark.triangle.fill" : "circle.dashed")
                        .foregroundStyle(moleSetupTint)
                }

                VStack(alignment: .leading, spacing: 3) {
                    Text("Mole Engine")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(Color.textPrimary)
                    Text(ApplicationLanguage.localizedString(manager.moleSetupMessage))
                        .font(.caption)
                        .foregroundStyle(manager.moleSetupState == .failed ? Color.statusWarning : Color.textSecondary)
                        .textSelection(.enabled)
                }

                Spacer()
            }

            if !manager.candidates.isEmpty {
                HStack(spacing: 22) {
                    summaryValue(label: "Files", value: "\(manager.candidates.count)")
                    summaryValue(label: "Folders", value: "\(manager.folderCount)")
                    summaryValue(label: "Potential space", value: ByteCountFormatter.string(fromByteCount: manager.totalSizeBytes, countStyle: .file))
                }
            }

            Text("Only files inside your user folder are included. Trash contents and system-level paths are skipped.")
                .font(.caption2)
                .foregroundStyle(Color.textTertiary)

            if let warning = manager.scanWarning {
                Text(ApplicationLanguage.localizedString(warning))
                    .font(.caption)
                    .foregroundStyle(Color.statusWarning)
                    .textSelection(.enabled)
            }
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var resultControls: some View {
        HStack(spacing: 10) {
            Picker("File Type", selection: $selectedFileType) {
                Text("All Types").tag("All Types")
                ForEach(manager.fileTypes, id: \.self) { fileType in
                    Text(fileType).tag(fileType)
                }
            }
            .frame(maxWidth: 180)
            .disabled(manager.candidates.isEmpty || manager.isBusy || manager.isRefreshingPresentation)

            Button("Select Visible") {
                selectVisibleItems()
            }
            .buttonStyle(.themeSecondary)
            .disabled(manager.filteredCandidates.isEmpty || manager.isBusy || manager.isRefreshingPresentation)

            Button("Clear Selection") {
                selectedPaths = []
                refreshFolderSelectionState()
            }
            .buttonStyle(.themeSecondary)
            .disabled(selectedPaths.isEmpty || manager.isBusy)

            Spacer()

            Text("\(selectedPaths.count) selected")
                .font(.caption)
                .foregroundStyle(Color.textSecondary)

            Button {
                showingConfirmation = true
            } label: {
                Label("Move to Trash…", systemImage: "trash")
            }
            .buttonStyle(.themePrimary)
            .disabled(selectedPaths.isEmpty || manager.isBusy)
        }
    }

    private var emptyState: some View {
        VStack(alignment: .leading, spacing: 8) {
            Label(ApplicationLanguage.localizedString(emptyStateTitle), systemImage: "folder.badge.magnifyingglass")
                .font(.headline)
                .foregroundStyle(Color.textPrimary)
            Text(ApplicationLanguage.localizedString(emptyStateDescription))
                .font(.subheadline)
                .foregroundStyle(Color.textSecondary)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var folderList: some View {
        LazyVStack(alignment: .leading, spacing: 10) {
            ForEach(manager.folderPaths, id: \.self) { folderPath in
                if let items = manager.groupedItemsByFolder[folderPath] {
                    folderGroup(folderPath, items: items)
                }
            }
        }
    }

    private func folderGroup(_ folderPath: String, items: [BeagleXCleanerItem]) -> some View {
        DisclosureGroup(isExpanded: expansionBinding(for: folderPath)) {
            LazyVStack(spacing: 0) {
                ForEach(items) { item in
                    fileRow(item)
                    if item.id != items.last?.id { Divider() }
                }
            }
            .padding(.top, 8)
        } label: {
            HStack(spacing: 12) {
                Toggle(isOn: folderSelectionBinding(for: folderPath, items: items)) {
                    EmptyView()
                }
                .labelsHidden()

                VStack(alignment: .leading, spacing: 4) {
                    Text(folderPath)
                        .font(.system(.caption, design: .monospaced))
                        .foregroundStyle(Color.textPrimary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    let summary = manager.folderSummaries[folderPath]
                    Text("\(summary?.fileCount ?? items.count) file(s) · \(summary?.engineSummary ?? "")")
                        .font(.caption2)
                        .foregroundStyle(Color.textTertiary)
                }

                Spacer()

                Text(ByteCountFormatter.string(fromByteCount: manager.folderSummaries[folderPath]?.totalSizeBytes ?? 0, countStyle: .file))
                    .font(.caption.monospaced())
                    .foregroundStyle(Color.textSecondary)
            }
            .contentShape(Rectangle())
        }
        .padding(14)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 12))
    }

    private func fileRow(_ item: BeagleXCleanerItem) -> some View {
        HStack(spacing: 12) {
            Toggle(isOn: itemSelectionBinding(for: item.path)) {
                EmptyView()
            }
            .labelsHidden()

            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 8) {
                    Text(item.name)
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(Color.textPrimary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    Text(item.fileType)
                        .font(.caption2)
                        .foregroundStyle(Color.textTertiary)
                    Text(item.safetyLevel.title)
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(safetyColor(for: item.safetyLevel))
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(safetyColor(for: item.safetyLevel).opacity(0.12), in: Capsule())
                }
                Text(ApplicationLanguage.localizedString(categorySummary(for: item)))
                    .font(.caption2)
                    .foregroundStyle(Color.textTertiary)
                if let caution = item.caution {
                    Text(caution)
                        .font(.caption2)
                        .foregroundStyle(Color.statusWarning)
                }
            }

            Spacer(minLength: 8)

            Text(ByteCountFormatter.string(fromByteCount: item.sizeBytes, countStyle: .file))
                .font(.caption.monospaced())
                .foregroundStyle(Color.textSecondary)
        }
        .padding(.vertical, 9)
    }

    private var outputCard: some View {
        DisclosureGroup {
            ScrollView {
                Text(manager.operationOutput)
                    .font(.system(.caption, design: .monospaced))
                    .foregroundStyle(Color.textSecondary)
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(maxHeight: 280)
        } label: {
            Label("Scan and Cleanup Log", systemImage: "terminal")
                .font(.headline)
                .foregroundStyle(Color.textPrimary)
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var scanProgressLabel: String {
        switch manager.scanState {
        case .scanningCache: return "Cache…"
        case .scanningMole: return "Mole…"
        case .mergingResults: return "Merging…"
        case .cleaning: return "Cleaning…"
        case .idle, .ready: return "Scanning…"
        }
    }

    private var moleSetupTint: Color {
        switch manager.moleSetupState {
        case .ready: return Color.statusSuccess
        case .failed: return Color.statusWarning
        case .notChecked, .checking, .installing: return Color.textTertiary
        }
    }

    private var emptyStateTitle: String {
        manager.hasScannedThisSession ? "No files available to clean" : "No scan results yet"
    }

    private var emptyStateDescription: String {
        if manager.isPreparingMole {
            return manager.moleSetupMessage
        }
        if manager.moleSetupState == .failed {
            return manager.moleSetupError ?? manager.moleSetupMessage
        }
        if manager.isBusy {
            return manager.statusMessage
        }
        if manager.hasScannedThisSession {
            return "No scan results remain. You can run Rescan at any time."
        }
        return "Start Scan checks cache folders first, then runs a Mole dry-run preview. Scanning never removes files."
    }

    private func summaryValue(label: String, value: String) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(ApplicationLanguage.localizedString(label)).font(.caption2).foregroundStyle(Color.textTertiary)
            Text(value).font(.caption.weight(.semibold)).foregroundStyle(Color.textPrimary)
        }
    }

    private func itemSelectionBinding(for path: String) -> Binding<Bool> {
        Binding(
            get: { selectedPaths.contains(path) },
            set: { isSelected in
                if isSelected { selectedPaths.insert(path) }
                else { selectedPaths.remove(path) }
                refreshFolderSelectionState()
            }
        )
    }

    private func folderSelectionBinding(for folderPath: String, items: [BeagleXCleanerItem]) -> Binding<Bool> {
        Binding(
            get: { !items.isEmpty && fullySelectedFolders.contains(folderPath) },
            set: { isSelected in
                updateFolderSelection(items, selected: isSelected)
            }
        )
    }

    private func expansionBinding(for folderPath: String) -> Binding<Bool> {
        Binding(
            get: { expandedFolders.contains(folderPath) },
            set: { isExpanded in
                if isExpanded { expandedFolders.insert(folderPath) }
                else { expandedFolders.remove(folderPath) }
            }
        )
    }

    private func engineSummary(for item: BeagleXCleanerItem) -> String {
        item.engines.map { ApplicationLanguage.localizedString($0.rawValue) }.sorted().joined(separator: " + ")
    }

    private func categorySummary(for item: BeagleXCleanerItem) -> String {
        let categories = item.categories.map(\.title).sorted().joined(separator: ", ")
        let modules = item.modules.map(\.title).sorted().joined(separator: ", ")
        let engines = engineSummary(for: item)
        return [categories, modules, engines].filter { !$0.isEmpty }.joined(separator: " · ")
    }

    private func safetyColor(for level: OSXClearRule.SafetyLevel) -> Color {
        switch level {
        case .safe: Color.statusSuccess
        case .caution: Color.statusWarning
        case .manualReview: Color.red
        }
    }

    private func startScan() {
        selectedPaths = []
        refreshFolderSelectionState()
        selectedFileType = "All Types"
        Task {
            await portsManager.withOperationLog("OSXClear scan with Cache and Mole") {
                await manager.scan()
            } failureMessage: { _ in manager.scanWarning }
        }
    }

    private func cleanSelected() {
        let selected = selectedPaths
        Task {
            let paths = await Task.detached(priority: .utility) { Array(selected) }.value
            guard let result = await portsManager.withOperationLog(
                "OSXClear move \(paths.count) selected file(s) to Trash",
                operation: { await manager.moveToTrash(paths: paths) },
                failureMessage: { result in
                    guard let result else { return "The cleanup operation did not start." }
                    return result.failures.isEmpty ? nil : "\(result.failures.count) file(s) could not be moved."
                }
            ) else { return }
            let currentSelection = selectedPaths
            let processedResult = await Task.detached(priority: .utility) {
                (
                    selection: currentSelection.subtracting(Set(result.movedPaths)),
                    movedLogs: result.movedPaths.map { "[OSXClear] Moved to Trash: \($0)" },
                    failureLogs: result.failures.map { "[OSXClear] Failed to move to Trash: \($0)" },
                    failureSummary: result.failures.joined(separator: "\n")
                )
            }.value
            selectedPaths = processedResult.selection
            refreshFolderSelectionState()
            OperationLogFile.shared.record(contentsOf: processedResult.movedLogs)
            if selectedFileType != "All Types", !manager.fileTypes.contains(selectedFileType) {
                selectedFileType = "All Types"
            }
            let cleanedCount = result.movedPaths.count
            portsManager.appendConsoleLog("[OSXClear] Moved \(cleanedCount) selected file(s) to Trash.")
            automationManager.recordAction(
                "Clean Selected Files",
                target: "OSXClear scan results",
                detail: "Moved \(cleanedCount) file(s) to Trash."
            )
            if !result.failures.isEmpty {
                OperationLogFile.shared.record(contentsOf: processedResult.failureLogs)
                errorMessage = processedResult.failureSummary
            }
        }
    }

    private func selectVisibleItems() {
        let currentSelection = selectedPaths
        let visibleCandidates = manager.filteredCandidates
        Task {
            let combinedSelection = await Task.detached(priority: .utility) {
                currentSelection.union(visibleCandidates.map(\.path))
            }.value
            selectedPaths = combinedSelection
            refreshFolderSelectionState()
        }
    }

    private func updateFolderSelection(_ items: [BeagleXCleanerItem], selected: Bool) {
        let currentSelection = selectedPaths
        Task {
            let updatedSelection = await Task.detached(priority: .utility) {
                let paths = items.map(\.path)
                return selected ? currentSelection.union(paths) : currentSelection.subtracting(paths)
            }.value
            selectedPaths = updatedSelection
            refreshFolderSelectionState()
        }
    }

    private func refreshFolderSelectionState(using updatedGroups: [String: [BeagleXCleanerItem]]? = nil) {
        folderSelectionGeneration += 1
        let generation = folderSelectionGeneration
        let groups = updatedGroups ?? manager.groupedItemsByFolder
        let selectedPaths = selectedPaths
        Task {
            let selectedFolders = await Task.detached(priority: .utility) {
                Set(groups.compactMap { folderPath, items in
                    !items.isEmpty && items.allSatisfy { selectedPaths.contains($0.path) } ? folderPath : nil
                })
            }.value
            guard generation == folderSelectionGeneration else { return }
            fullySelectedFolders = selectedFolders
        }
    }
}
