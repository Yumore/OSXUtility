import SwiftUI
import FinderSync

struct InstalledApplicationsUninstallView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @EnvironmentObject private var automationManager: BeagleXAutomationManager
    @EnvironmentObject private var finderUninstallCoordinator: FinderUninstallCoordinator
    @Environment(\.scenePhase) private var scenePhase
    @ObservedObject var collectionStore: ApplicationCollectionStore
    @State private var applications: [BeagleXManagedApp] = []
    @State private var selectedApplicationKeys = Set<String>()
    @State private var selectedResidualPaths: [String: Set<String>] = [:]
    @State private var pendingUninstall: [BeagleXManagedApp] = []
    @State private var showingUninstallConfirmation = false
    @State private var isLoading = false
    @State private var isUninstalling = false
    @State private var errorMessage: String?
    @State private var searchText = ""
    @State private var selectedSort: ApplicationUninstallerSort = .name
    @State private var selectedCollectionID = "all"
    @State private var showingCollectionPrompt = false
    @State private var newCollectionName = ""
    @State private var finderIntegrationEnabled = FIFinderSyncController.isExtensionEnabled

    private var selectedCollection: ApplicationCollection? {
        guard let id = UUID(uuidString: selectedCollectionID) else { return nil }
        return collectionStore.collections.first { $0.id == id }
    }

    private var visibleApplications: [BeagleXManagedApp] {
        let query = searchText.trimmingCharacters(in: .whitespacesAndNewlines)
        let filtered = applications.filter { app in
            guard !app.isSystemApp else { return false }
            let matchesSearch = query.isEmpty
                || app.name.localizedCaseInsensitiveContains(query)
                || app.bundleIdentifier.localizedCaseInsensitiveContains(query)
                || app.developer.localizedCaseInsensitiveContains(query)
            let matchesCollection = selectedCollection.map { $0.applicationKeys.contains(app.id) } ?? true
            return matchesSearch && matchesCollection
        }
        return selectedSort.sorted(filtered)
    }

    var body: some View {
        VStack(spacing: 0) {
            header
            collectionTabs
            ScrollView {
                LazyVStack(spacing: 10) {
                    if isLoading && applications.isEmpty {
                        ProgressView("Scanning application…")
                            .frame(maxWidth: .infinity, minHeight: 180)
                    } else if visibleApplications.isEmpty {
                        ContentUnavailableView(
                            "No Applications",
                            systemImage: "app.dashed",
                            description: Text("No matching applications")
                        )
                        .frame(maxWidth: .infinity, minHeight: 180)
                    } else {
                        ForEach(visibleApplications) { app in
                            applicationRow(app)
                        }
                    }
                }
                .frame(maxWidth: 1040, alignment: .leading)
                .padding(20)
                .frame(maxWidth: .infinity, alignment: .top)
            }
            .background(Color.surfacePrimary)
        }
        .background(Color.surfacePrimary)
        .task {
            await refresh()
            handleFinderRequest()
        }
        .onAppear { refreshFinderIntegrationState() }
        .onChange(of: scenePhase) { _, phase in
            if phase == .active { refreshFinderIntegrationState() }
        }
        .onChange(of: finderUninstallCoordinator.request?.id) { _, requestID in
            guard requestID != nil else { return }
            Task {
                if applications.isEmpty { await refresh() }
                handleFinderRequest()
            }
        }
        .confirmationDialog(
            uninstallDialogTitle,
            isPresented: $showingUninstallConfirmation,
            titleVisibility: .visible
        ) {
            Button("Move to Trash", role: .destructive) {
                uninstall(pendingUninstall)
            }
            Button("Cancel", role: .cancel) { pendingUninstall = [] }
        } message: {
            Text(uninstallDialogMessage)
        }
        .alert("Uninstall failed.", isPresented: Binding(
            get: { errorMessage != nil },
            set: { if !$0 { errorMessage = nil } }
        )) {
            Button("OK", role: .cancel) { errorMessage = nil }
        } message: {
            Text(ApplicationLanguage.localizedString(errorMessage ?? ""))
        }
        .alert("New Collection", isPresented: $showingCollectionPrompt) {
            TextField("Collection name", text: $newCollectionName)
            Button("New Collection") { createCollection() }
            Button("Cancel", role: .cancel) { newCollectionName = "" }
        } message: {
            Text("Collections only organize apps — they never change what's installed.")
        }
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                VStack(alignment: .leading, spacing: 4) {
                    Text("Installed Applications")
                        .font(.title2.bold())
                        .foregroundStyle(Color.textPrimary)
                    Text("Select multiple applications to uninstall together")
                        .font(.caption)
                        .foregroundStyle(Color.textSecondary)
                }
                Spacer()
                Button {
                    FIFinderSyncController.showExtensionManagementInterface()
                } label: {
                    Label(
                        finderIntegrationEnabled ? "Finder Menu Enabled" : "Enable Finder Menu",
                        systemImage: finderIntegrationEnabled ? "checkmark.circle" : "cursorarrow.click"
                    )
                }
                .buttonStyle(.plain)
                .foregroundStyle(finderIntegrationEnabled ? Color.green : Color.textSecondary)
                Button {
                    Task { await refresh() }
                } label: {
                    if isLoading { ProgressView().controlSize(.small) }
                    else { Label("Rescan", systemImage: "arrow.clockwise") }
                }
                .buttonStyle(.themeSecondary)
                .disabled(isLoading || isUninstalling)
            }

            HStack(spacing: 10) {
                ThemedSearchField(placeholder: "Search applications", text: $searchText)
                    .frame(maxWidth: .infinity)
                Picker("Sort by", selection: $selectedSort) {
                    ForEach(ApplicationUninstallerSort.allCases) { option in
                        Text(ApplicationLanguage.localizedString(option.rawValue)).tag(option)
                    }
                }
                .fixedSize()
                Button {
                    showingCollectionPrompt = true
                } label: {
                    Label("New Collection", systemImage: "folder.badge.plus")
                }
                .buttonStyle(.themeSecondary)
                Button {
                    pendingUninstall = applications.filter { selectedApplicationKeys.contains($0.id) }
                    showingUninstallConfirmation = !pendingUninstall.isEmpty
                } label: {
                    Label("Batch Uninstall", systemImage: "trash")
                    Text("(\(selectedApplicationKeys.count))")
                }
                .buttonStyle(.themeAccent)
                .disabled(selectedApplicationKeys.isEmpty || isLoading || isUninstalling)
            }
        }
        .padding(.horizontal, 24)
        .padding(.top, 20)
        .padding(.bottom, 12)
        .background(Color.surfacePrimary)
    }

    private var collectionTabs: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                collectionTab("All Applications", id: "all")
                ForEach(collectionStore.collections) { collection in
                    collectionTab(collection.name, id: collection.id.uuidString)
                        .contextMenu {
                            Button("Delete Collection", role: .destructive) {
                                collectionStore.delete(collection.id)
                                if selectedCollectionID == collection.id.uuidString { selectedCollectionID = "all" }
                                portsManager.appendConsoleLog("[Collections] Deleted collection \(collection.name).")
                            }
                        }
                }
            }
            .padding(.horizontal, 24)
            .padding(.bottom, 8)
        }
        .background(Color.surfacePrimary)
    }

    private func collectionTab(_ title: String, id: String) -> some View {
        Button {
            selectedCollectionID = id
        } label: {
            Text(title)
                .font(.caption.weight(.semibold))
                .foregroundStyle(selectedCollectionID == id ? Color.textOnAccent : Color.textSecondary)
                .padding(.horizontal, 12)
                .padding(.vertical, 7)
                .background(selectedCollectionID == id ? Color.brandPrimary : Color.surfaceElevated, in: Capsule())
        }
        .buttonStyle(.plain)
    }

    private func applicationRow(_ app: BeagleXManagedApp) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 12) {
                Toggle(isOn: selection(for: app)) { EmptyView() }
                    .labelsHidden()
                    .toggleStyle(.checkbox)
                    .accessibilityLabel("Select \(app.name)")

                Image(systemName: "app.fill")
                    .font(.title2)
                    .foregroundStyle(Color.brandPrimary)
                    .frame(width: 34)

                VStack(alignment: .leading, spacing: 3) {
                    Text(app.name)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(Color.textPrimary)
                    Text("\(app.bundleIdentifier) · \(app.version)")
                        .font(.caption)
                        .foregroundStyle(Color.textSecondary)
                    Text("\(app.developer.isEmpty ? "Unknown Developer" : app.developer) · Added \(app.installDate.formatted(date: .abbreviated, time: .omitted))")
                        .font(.caption2)
                        .foregroundStyle(Color.textTertiary)
                    Text(app.path)
                        .font(.system(.caption2, design: .monospaced))
                        .foregroundStyle(Color.textTertiary)
                        .lineLimit(1)
                        .textSelection(.enabled)
                }
                Spacer(minLength: 12)
                Text(ByteCountFormatter.string(fromByteCount: app.sizeBytes, countStyle: .file))
                    .font(.caption.monospaced())
                    .foregroundStyle(Color.textSecondary)
                collectionMenu(for: app)
                Button {
                    pendingUninstall = [app]
                    showingUninstallConfirmation = true
                } label: {
                    Text("Uninstall…")
                }
                .buttonStyle(.themeSecondary)
                .disabled(isUninstalling || isLoading)
            }

            if !app.residuals.isEmpty {
                DisclosureGroup("Remove Leftovers") {
                    VStack(alignment: .leading, spacing: 8) {
                        ForEach(app.residuals) { residual in
                            Toggle(isOn: residualSelection(residual, for: app)) {
                                VStack(alignment: .leading, spacing: 3) {
                                    HStack {
                                        Text(ApplicationLanguage.localizedString(residual.name)).font(.caption.weight(.medium))
                                        Spacer()
                                        Text(ByteCountFormatter.string(fromByteCount: residual.sizeBytes, countStyle: .file))
                                            .font(.caption2.monospaced())
                                    }
                                    Text(residual.path)
                                        .font(.system(.caption2, design: .monospaced))
                                        .foregroundStyle(Color.textTertiary)
                                        .textSelection(.enabled)
                                    Text(ApplicationLanguage.localizedString(residual.explanation))
                                        .font(.caption2)
                                        .foregroundStyle(Color.textSecondary)
                                }
                            }
                            .toggleStyle(.checkbox)
                        }
                    }
                    .padding(.top, 8)
                }
                .font(.caption)
                .foregroundStyle(Color.textSecondary)
                .padding(.leading, 48)
            }
        }
        .padding(14)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 12))
    }

    @ViewBuilder
    private func collectionMenu(for app: BeagleXManagedApp) -> some View {
        if !collectionStore.collections.isEmpty {
            Menu {
                ForEach(collectionStore.collections) { collection in
                    if collection.applicationKeys.contains(app.id) {
                        Button("Remove from \(collection.name)") {
                            collectionStore.remove(app.id, from: collection.id)
                            portsManager.appendConsoleLog("[Collections] Removed \(app.name) from \(collection.name).")
                        }
                    } else {
                        Button("Add to \(collection.name)") {
                            collectionStore.add(app.id, to: collection.id)
                            portsManager.appendConsoleLog("[Collections] Added \(app.name) to \(collection.name).")
                        }
                    }
                }
            } label: {
                Image(systemName: "folder")
                    .frame(width: 28, height: 28)
            }
            .menuStyle(.borderlessButton)
            .accessibilityLabel("Manage collections for \(app.name)")
        }
    }

    private func selection(for app: BeagleXManagedApp) -> Binding<Bool> {
        Binding(
            get: { selectedApplicationKeys.contains(app.id) },
            set: { selected in
                if selected { selectedApplicationKeys.insert(app.id) }
                else { selectedApplicationKeys.remove(app.id) }
            }
        )
    }

    private func residualSelection(_ residual: BeagleXAppResidual, for app: BeagleXManagedApp) -> Binding<Bool> {
        Binding(
            get: { selectedResidualPaths[app.id, default: []].contains(residual.path) },
            set: { selected in
                if selected { selectedResidualPaths[app.id, default: []].insert(residual.path) }
                else { selectedResidualPaths[app.id, default: []].remove(residual.path) }
            }
        )
    }

    private var uninstallDialogTitle: LocalizedStringKey {
        pendingUninstall.count == 1
            ? "Uninstall \(pendingUninstall.first?.name ?? "application")?"
            : "Uninstall \(pendingUninstall.count) Apps"
    }

    private var uninstallDialogMessage: LocalizedStringKey {
        "Selected applications and reviewed leftovers will move to Trash. Application support, preferences, and sandbox data may contain user-created files."
    }

    private func createCollection() {
        let newID = collectionStore.create(name: newCollectionName, applicationKeys: selectedApplicationKeys)
        if let newID {
            selectedCollectionID = newID.uuidString
            portsManager.appendConsoleLog("[Collections] Created collection \(newCollectionName.trimmingCharacters(in: .whitespacesAndNewlines)) with \(selectedApplicationKeys.count) app(s).")
        }
        else { errorMessage = "Enter a new name for this collection." }
        newCollectionName = ""
    }

    private func refresh() async {
        guard !isLoading else { return }
        isLoading = true
        defer { isLoading = false }
        let service = BeagleXApplicationService()
        applications = await portsManager.withOperationLog(
            "Find installed applications and Bundle ID leftovers",
            operation: { await service.discover() }
        )
        let availableKeys = Set(applications.map(\.id))
        selectedApplicationKeys.formIntersection(availableKeys)
        portsManager.appendConsoleLog("[Applications] Found \(applications.count) user application(s) for uninstall review.")
    }

    private func handleFinderRequest() {
        guard let pending = finderUninstallCoordinator.request,
              let request = finderUninstallCoordinator.consumeRequest(id: pending.id) else { return }
        let requestedPaths = Set(request.applicationPaths.map { URL(fileURLWithPath: $0).standardizedFileURL.path })
        let matches = applications.filter { requestedPaths.contains(URL(fileURLWithPath: $0.path).standardizedFileURL.path) }
        selectedApplicationKeys.formUnion(matches.map(\.id))
        portsManager.appendConsoleLog("[Finder] Opened uninstall review for \(matches.count) selected application(s).")
        if matches.count != requestedPaths.count {
            portsManager.appendConsoleLog("[Finder] \(requestedPaths.count - matches.count) selected app(s) are outside the supported Applications folders or could not be verified.")
        }
    }

    private func refreshFinderIntegrationState() {
        finderIntegrationEnabled = FIFinderSyncController.isExtensionEnabled
    }

    private func uninstall(_ apps: [BeagleXManagedApp]) {
        guard !apps.isEmpty, !isUninstalling else { return }
        isUninstalling = true
        let service = BeagleXApplicationService()
        Task {
            defer {
                isUninstalling = false
                pendingUninstall = []
            }
            var removedKeys = Set<String>()
            var failures: [String] = []
            for app in apps {
                let residuals = selectedResidualPaths[app.id, default: []]
                do {
                    _ = try await portsManager.withOperationLog(
                        "Move \(app.name) and \(residuals.count) reviewed leftover(s) to Trash"
                    ) {
                        try await service.uninstall(app, residualPaths: residuals, using: portsManager)
                    }
                    removedKeys.insert(app.id)
                    automationManager.recordAction(
                        "Uninstall App",
                        target: app.name,
                        detail: "Moved the app and \(residuals.count) reviewed leftover(s) to Trash."
                    )
                } catch {
                    failures.append("\(app.name): \(error.localizedDescription)")
                }
            }
            selectedApplicationKeys.subtract(removedKeys)
            for key in removedKeys { selectedResidualPaths[key] = nil }
            await refresh()
            if !failures.isEmpty { errorMessage = failures.joined(separator: "\n") }
        }
    }
}
