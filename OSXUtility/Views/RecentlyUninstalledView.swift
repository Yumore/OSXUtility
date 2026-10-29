import SwiftUI

struct RecentlyUninstalledView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @State private var records: [ApplicationUninstallRecord] = []
    @State private var restorableItemIDs: [UUID: Set<String>] = [:]
    @State private var isLoading = false
    @State private var restoringRecordID: UUID?
    @State private var errorMessage: String?

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                VStack(alignment: .leading, spacing: 4) {
                    Text("Recently Uninstalled")
                        .font(.title2.bold())
                        .foregroundStyle(Color.textPrimary)
                    Text("Apps you uninstall with OSXUtility appear here, where you can review or restore them.")
                        .font(.caption)
                        .foregroundStyle(Color.textSecondary)
                }
                Spacer()
                Button { Task { await refresh() } } label: {
                    if isLoading { ProgressView().controlSize(.small) }
                    else { Label("Refresh", systemImage: "arrow.clockwise") }
                }
                .buttonStyle(.themeSecondary)
                .disabled(isLoading || restoringRecordID != nil)
            }
            .padding(24)

            if records.isEmpty && !isLoading {
                ContentUnavailableView(
                    "No Uninstall History",
                    systemImage: "clock.arrow.circlepath",
                    description: Text("Apps you uninstall with OSXUtility appear here, where you can review or restore them.")
                )
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                List(records) { record in
                    recordRow(record)
                }
                .listStyle(.inset(alternatesRowBackgrounds: true))
                .scrollContentBackground(.hidden)
            }
        }
        .background(Color.surfacePrimary)
        .task { await refresh() }
        .alert("Restore failed.", isPresented: Binding(
            get: { errorMessage != nil },
            set: { if !$0 { errorMessage = nil } }
        )) {
            Button("OK", role: .cancel) { errorMessage = nil }
        } message: {
            Text(ApplicationLanguage.localizedString(errorMessage ?? ""))
        }
    }

    private func recordRow(_ record: ApplicationUninstallRecord) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .top, spacing: 12) {
                Image(systemName: "app.fill")
                    .font(.title2)
                    .foregroundStyle(Color.brandPrimary)
                VStack(alignment: .leading, spacing: 3) {
                    Text(record.applicationName)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(Color.textPrimary)
                    Text("\(record.bundleIdentifier) · Version \(record.applicationVersion)")
                        .font(.caption)
                        .foregroundStyle(Color.textSecondary)
                    Text(record.uninstalledAt.formatted(date: .abbreviated, time: .shortened))
                        .font(.caption2)
                        .foregroundStyle(Color.textTertiary)
                }
                Spacer()
                Button {
                    restore(record)
                } label: {
                    if restoringRecordID == record.id { ProgressView().controlSize(.small) }
                    else { Label("Restore from Trash", systemImage: "arrow.uturn.backward") }
                }
                .buttonStyle(.themeSecondary)
                .disabled(restorableItemIDs[record.id, default: []].isEmpty || restoringRecordID != nil)
                Button("Forget History", role: .destructive) {
                    Task {
                        do {
                            try await portsManager.withOperationLog("Forget uninstall history for \(record.applicationName)") {
                                try await ApplicationUninstallHistoryStore.shared.remove(id: record.id)
                            }
                        } catch {
                            errorMessage = error.localizedDescription
                        }
                        await refresh()
                    }
                }
                .buttonStyle(.plain)
                .foregroundStyle(Color.textTertiary)
            }

            ForEach(record.items) { item in
                HStack(alignment: .top, spacing: 8) {
                    Image(systemName: item.kind == .application ? "app" : "doc")
                        .foregroundStyle(Color.textTertiary)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(item.displayName)
                            .font(.caption.weight(.medium))
                        Text(item.originalPath)
                            .font(.system(.caption2, design: .monospaced))
                            .foregroundStyle(Color.textTertiary)
                            .lineLimit(1)
                            .textSelection(.enabled)
                    }
                    Spacer()
                    if restorableItemIDs[record.id, default: []].contains(item.id) {
                        Text("In Trash")
                            .font(.caption2)
                            .foregroundStyle(Color.green)
                    } else {
                        Text("No longer in the Trash")
                            .font(.caption2)
                            .foregroundStyle(Color.textTertiary)
                    }
                }
                .padding(.leading, 42)
            }
        }
        .padding(.vertical, 8)
    }

    private func refresh() async {
        isLoading = true
        defer { isLoading = false }
        let loadedRecords = await portsManager.withOperationLog("Load recently uninstalled application history") {
            await ApplicationUninstallHistoryStore.shared.records()
        }
        let availability = await Task.detached(priority: .utility) {
            Dictionary(uniqueKeysWithValues: loadedRecords.map { record in
                let available = Set(record.items.compactMap { item -> String? in
                    guard let path = item.trashedPath, FileManager.default.fileExists(atPath: path) else { return nil }
                    return item.id
                })
                return (record.id, available)
            })
        }.value
        records = loadedRecords
        restorableItemIDs = availability
    }

    private func restore(_ record: ApplicationUninstallRecord) {
        guard restoringRecordID == nil else { return }
        restoringRecordID = record.id
        Task {
            defer { restoringRecordID = nil }
            do {
                try await portsManager.withOperationLog("Restore \(record.applicationName) from Trash") {
                    try await BeagleXApplicationService().restore(record, using: portsManager)
                }
                await portsManager.refreshApplications()
                await refresh()
            } catch {
                errorMessage = error.localizedDescription
                await refresh()
            }
        }
    }
}
