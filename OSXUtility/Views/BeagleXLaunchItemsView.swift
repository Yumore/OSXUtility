import SwiftUI

struct BeagleXLaunchItemsView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @EnvironmentObject private var automationManager: BeagleXAutomationManager
    @State private var items: [BeagleXLaunchItem] = []
    @State private var selectedItem: BeagleXLaunchItem?
    @State private var deleteTarget: BeagleXLaunchItem?
    @State private var showingDeleteConfirmation = false
    @State private var isLoading = false
    @State private var errorMessage: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                header
                launchItemList
            }
            .frame(maxWidth: 1000, alignment: .leading)
            .padding(24)
            .frame(maxWidth: .infinity, alignment: .top)
        }
        .background(Color.surfacePrimary)
        .task { await refresh() }
        .confirmationDialog("Move launch item to Trash?", isPresented: $showingDeleteConfirmation, titleVisibility: .visible) {
            Button("Disable and Move to Trash", role: .destructive) { deleteSelected() }
            Button("Cancel", role: .cancel) { deleteTarget = nil }
        } message: {
            Text("Removing a launch item can stop its background service. System items require administrator authorization.")
        }
        .alert("Launch Item Action Failed", isPresented: Binding(get: { errorMessage != nil }, set: { if !$0 { errorMessage = nil } })) {
            Button("OK", role: .cancel) { errorMessage = nil }
        } message: { Text(errorMessage ?? "") }
    }

    private var header: some View {
        HStack {
            VStack(alignment: .leading, spacing: 4) {
                Text("Launch Items").font(.largeTitle.bold()).foregroundStyle(Color.textPrimary)
                Text("Inspect and control launch agents, daemons, and the OSXUtility login item.")
                    .font(.subheadline).foregroundStyle(Color.textSecondary)
            }
            Spacer()
            Button { Task { await refresh() } } label: {
                if isLoading { ProgressView().controlSize(.small) }
                else { Label("Rescan", systemImage: "arrow.clockwise") }
            }
            .buttonStyle(.themeSecondary)
        }
    }

    private var launchItemList: some View {
        VStack(alignment: .leading, spacing: 0) {
            if items.isEmpty {
                Text(isLoading ? "Scanning launch item folders…" : "No launch agents or daemons were found.")
                    .font(.subheadline).foregroundStyle(Color.textSecondary).padding(18)
            } else {
                ForEach(items) { item in
                    HStack(spacing: 12) {
                        Image(systemName: item.isDisabled ? "pause.circle" : "power")
                            .foregroundStyle(item.isDisabled ? Color.statusWarning : Color.brandPrimary)
                        VStack(alignment: .leading, spacing: 4) {
                            Text(item.label).font(.subheadline.weight(.medium)).foregroundStyle(Color.textPrimary)
                            Text("\(item.kind.rawValue) · \(item.isDisabled ? "Disabled" : "Enabled")")
                                .font(.caption).foregroundStyle(Color.textSecondary)
                            Text(item.path).font(.system(.caption2, design: .monospaced)).foregroundStyle(Color.textTertiary).lineLimit(1)
                        }
                        Spacer()
                        Button(item.isDisabled ? "Enable" : "Disable") {
                            selectedItem = item
                            Task { await setEnabled(!item.isDisabled) }
                        }
                        .buttonStyle(.themeSecondary)
                        if item.kind != .loginItem {
                            Button {
                                deleteTarget = item
                                showingDeleteConfirmation = true
                            } label: {
                                Image(systemName: "trash")
                            }
                            .buttonStyle(.plain)
                            .foregroundStyle(Color.statusError)
                            .help("Move this launch item to Trash")
                        }
                    }
                    .padding(14)
                    Divider()
                }
            }
            Text("Third-party Login Items registered through System Settings are managed by macOS. The OSXUtility login item appears above and can also be changed in BeagleX Settings.")
                .font(.caption).foregroundStyle(Color.textTertiary).padding(14)
        }
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private func refresh() async {
        isLoading = true
        items = await Task.detached(priority: .utility) { BeagleXLaunchItemService().scan() }.value
        isLoading = false
    }

    private func setEnabled(_ enabled: Bool) async {
        guard let selectedItem else { return }
        do {
            try await BeagleXLaunchItemService().setEnabled(enabled, for: selectedItem, portsManager: portsManager)
            portsManager.appendConsoleLog("[BeagleX] \(enabled ? "Enabled" : "Disabled") launch item \(selectedItem.label).")
            automationManager.recordAction(enabled ? "Enable Launch Item" : "Disable Launch Item", target: selectedItem.label, detail: selectedItem.path)
            await refresh()
        } catch {
            errorMessage = error.localizedDescription
        }
        self.selectedItem = nil
    }

    private func deleteSelected() {
        guard let deleteTarget else { return }
        Task {
            do {
                if !deleteTarget.isDisabled {
                    try await BeagleXLaunchItemService().setEnabled(false, for: deleteTarget, portsManager: portsManager)
                }
                let disabledPath = deleteTarget.isDisabled ? deleteTarget.path : deleteTarget.path + ".disabled"
                let itemToDelete = BeagleXLaunchItem(
                    label: deleteTarget.label,
                    path: disabledPath,
                    kind: deleteTarget.kind,
                    isDisabled: true
                )
                try await BeagleXLaunchItemService().delete(itemToDelete, portsManager: portsManager)
                automationManager.recordAction("Remove Launch Item", target: deleteTarget.label, detail: deleteTarget.path)
                await refresh()
            } catch {
                errorMessage = error.localizedDescription
            }
        }
        self.deleteTarget = nil
    }
}
