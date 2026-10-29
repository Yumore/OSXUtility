import SwiftUI

struct OrphanedLeftoversView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @State private var leftovers: [BeagleXOrphanFile] = []
    @State private var selectedPaths = Set<String>()
    @State private var searchText = ""
    @State private var showingConfirmation = false
    @State private var isScanning = false
    @State private var isRemoving = false
    @State private var errorMessage: String?

    private var visibleLeftovers: [BeagleXOrphanFile] {
        let query = searchText.trimmingCharacters(in: .whitespacesAndNewlines)
        return leftovers.filter {
            query.isEmpty
                || $0.name.localizedCaseInsensitiveContains(query)
                || $0.bundleIdentifier.localizedCaseInsensitiveContains(query)
                || $0.path.localizedCaseInsensitiveContains(query)
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            header
            if isScanning && leftovers.isEmpty {
                ProgressView("Scanning for leftovers…")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if leftovers.isEmpty {
                ContentUnavailableView(
                    "No Leftovers Found",
                    systemImage: "sparkle.magnifyingglass",
                    description: Text("No leftover files were found in the supported user Library folders.")
                )
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                List(visibleLeftovers) { leftover in
                    Toggle(isOn: selection(for: leftover)) {
                        HStack(alignment: .top, spacing: 10) {
                            VStack(alignment: .leading, spacing: 3) {
                                Text(leftover.name)
                                    .font(.subheadline.weight(.semibold))
                                    .foregroundStyle(Color.textPrimary)
                                Text("\(leftover.bundleIdentifier) · \(ApplicationLanguage.localizedString(leftover.category))")
                                    .font(.caption)
                                    .foregroundStyle(Color.textSecondary)
                                Text(leftover.path)
                                    .font(.system(.caption2, design: .monospaced))
                                    .foregroundStyle(Color.textTertiary)
                                    .lineLimit(1)
                                    .textSelection(.enabled)
                                Text(ApplicationLanguage.localizedString(
                                    leftover.category == "Group Containers"
                                        ? "No installed app declares this App Group. Review its contents before removing."
                                        : "Review each candidate; it may contain user-created data."
                                ))
                                    .font(.caption2)
                                    .foregroundStyle(Color.orange)
                            }
                            Spacer(minLength: 12)
                            Text(ByteCountFormatter.string(fromByteCount: leftover.sizeBytes, countStyle: .file))
                                .font(.caption.monospaced())
                                .foregroundStyle(Color.textSecondary)
                        }
                    }
                    .toggleStyle(.checkbox)
                    .accessibilityLabel("Select orphaned file \(leftover.path)")
                }
                .listStyle(.inset(alternatesRowBackgrounds: true))
                .scrollContentBackground(.hidden)
            }
        }
        .background(Color.surfacePrimary)
        .task { await scan() }
        .confirmationDialog(
            "Move \(selectedPaths.count) Selected Leftovers to Trash?",
            isPresented: $showingConfirmation,
            titleVisibility: .visible
        ) {
            Button("Move to Trash", role: .destructive) { removeSelected() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Each selected path is rechecked before removal. Review every item because leftover folders can contain personal data.")
        }
        .alert("Uninstall failed.", isPresented: Binding(
            get: { errorMessage != nil },
            set: { if !$0 { errorMessage = nil } }
        )) {
            Button("OK", role: .cancel) { errorMessage = nil }
        } message: {
            Text(ApplicationLanguage.localizedString(errorMessage ?? ""))
        }
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                VStack(alignment: .leading, spacing: 4) {
                    Text("Leftover Scanner")
                        .font(.title2.bold())
                        .foregroundStyle(Color.textPrimary)
                    Text("Only supported locations in the current user's Library are scanned.")
                        .font(.caption)
                        .foregroundStyle(Color.textSecondary)
                }
                Spacer()
                Button { Task { await scan() } } label: {
                    if isScanning { ProgressView().controlSize(.small) }
                    else { Label("Scan Leftovers", systemImage: "magnifyingglass") }
                }
                .buttonStyle(.themeSecondary)
                .disabled(isScanning || isRemoving)
            }
            HStack(spacing: 10) {
                ThemedSearchField(placeholder: "Search leftovers", text: $searchText)
                    .frame(maxWidth: .infinity)
                Button("Select Visible") {
                    selectedPaths.formUnion(visibleLeftovers.map(\.path))
                }
                .buttonStyle(.themeSecondary)
                .disabled(visibleLeftovers.isEmpty || isRemoving)
                Button {
                    showingConfirmation = !selectedPaths.isEmpty
                } label: {
                    Label("Remove Leftovers", systemImage: "trash")
                    Text("(\(selectedPaths.count))")
                }
                .buttonStyle(.themeAccent)
                .disabled(selectedPaths.isEmpty || isScanning || isRemoving)
            }
        }
        .padding(24)
        .background(Color.surfacePrimary)
    }

    private func selection(for item: BeagleXOrphanFile) -> Binding<Bool> {
        Binding(
            get: { selectedPaths.contains(item.path) },
            set: { selected in
                if selected { selectedPaths.insert(item.path) }
                else { selectedPaths.remove(item.path) }
            }
        )
    }

    private func scan() async {
        guard !isScanning else { return }
        isScanning = true
        defer { isScanning = false }
        leftovers = await portsManager.withOperationLog("Scan for files left by manually deleted applications") {
            await BeagleXOrphanFileService().discover()
        }
        selectedPaths.formIntersection(Set(leftovers.map(\.path)))
        portsManager.appendConsoleLog("[OSXClear] Found \(leftovers.count) reviewable orphan candidate(s) in the current user's Library.")
    }

    private func removeSelected() {
        let selected = leftovers.filter { selectedPaths.contains($0.path) }
        guard !selected.isEmpty, !isRemoving else { return }
        isRemoving = true
        Task {
            defer { isRemoving = false }
            var failures: [String] = []
            for orphan in selected {
                do {
                    try await portsManager.withOperationLog("Move reviewed orphan \(orphan.bundleIdentifier) to Trash") {
                        try await BeagleXOrphanFileService().moveToTrash(orphan, using: portsManager)
                    }
                    selectedPaths.remove(orphan.path)
                } catch {
                    failures.append("\(orphan.path): \(error.localizedDescription)")
                }
            }
            await scan()
            if !failures.isEmpty { errorMessage = failures.joined(separator: "\n") }
        }
    }
}
