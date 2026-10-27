import SwiftUI

struct BeagleXUninstallerView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @EnvironmentObject private var automationManager: BeagleXAutomationManager
    @State private var applications: [BeagleXManagedApp] = []
    @State private var orphanContainers: [BeagleXOrphanContainer] = []
    @State private var selectedApp: BeagleXManagedApp?
    @State private var selectedResidualPaths = Set<String>()
    @State private var selectedOrphanPaths = Set<String>()
    @State private var showingConfirmation = false
    @State private var showingOrphanConfirmation = false
    @State private var isLoading = false
    @State private var isUninstalling = false
    @State private var errorMessage: String?
    @State private var searchText = ""

    private var visibleApplications: [BeagleXManagedApp] {
        applications.filter { !$0.isSystemApp && ($0.name.localizedCaseInsensitiveContains(searchText) || searchText.isEmpty) }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                header
                TextField("Filter applications", text: $searchText)
                    .textFieldStyle(.roundedBorder)
                appList
                orphanContainerList
            }
            .frame(maxWidth: 1000, alignment: .leading)
            .padding(24)
            .frame(maxWidth: .infinity, alignment: .top)
        }
        .background(Color.surfacePrimary)
        .task { await refresh() }
        .confirmationDialog(
            "Uninstall \(selectedApp?.name ?? "application")?",
            isPresented: $showingConfirmation,
            titleVisibility: .visible
        ) {
            Button("Move App to Trash", role: .destructive) { uninstallSelected() }
            Button("Cancel", role: .cancel) {
                selectedApp = nil
                selectedResidualPaths = []
            }
        } message: {
            Text("The app and \(selectedResidualPaths.count) individually selected leftover(s) will be moved. Application support, preferences, and sandbox data may contain user data.")
        }
        .confirmationDialog(
            "Move \(selectedOrphanPaths.count) orphan container(s) to Trash?",
            isPresented: $showingOrphanConfirmation,
            titleVisibility: .visible
        ) {
            Button("Move Selected to Trash", role: .destructive) { moveSelectedOrphans() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("These containers have no matching app in the standard application folders. Review each bundle ID and path before continuing.")
        }
        .alert("Uninstall Failed", isPresented: Binding(get: { errorMessage != nil }, set: { if !$0 { errorMessage = nil } })) {
            Button("OK", role: .cancel) { errorMessage = nil }
        } message: { Text(ApplicationLanguage.localizedString(errorMessage ?? "")) }
    }

    private var header: some View {
        HStack {
            VStack(alignment: .leading, spacing: 4) {
                Text("App Uninstaller").font(.largeTitle.bold()).foregroundStyle(Color.textPrimary)
                Text("Review user-installed apps and related Library files before removal.")
                    .font(.subheadline).foregroundStyle(Color.textSecondary)
            }
            Spacer()
            Button { Task { await refresh() } } label: {
                if isUninstalling { ProgressView().controlSize(.small); Text("Uninstalling…") }
                else if isLoading { ProgressView().controlSize(.small) }
                else { Label("Rescan", systemImage: "arrow.clockwise") }
            }
            .buttonStyle(.themeSecondary)
            .disabled(isLoading || isUninstalling)
        }
    }

    private var appList: some View {
        VStack(alignment: .leading, spacing: 0) {
            if visibleApplications.isEmpty {
                Text(isLoading ? "Finding applications…" : "No user-installed apps were found.")
                    .font(.subheadline).foregroundStyle(Color.textSecondary).padding(18)
            } else {
                ForEach(visibleApplications) { app in
                    VStack(alignment: .leading, spacing: 10) {
                        HStack(spacing: 12) {
                            Image(systemName: "app.fill").font(.title2).foregroundStyle(Color.brandPrimary)
                            VStack(alignment: .leading, spacing: 4) {
                                Text(app.name).font(.subheadline.weight(.semibold)).foregroundStyle(Color.textPrimary)
                                Text("\(app.bundleIdentifier) · \(app.version)")
                                    .font(.caption).foregroundStyle(Color.textSecondary)
                                Text(app.path).font(.system(.caption2, design: .monospaced)).foregroundStyle(Color.textTertiary).lineLimit(1)
                                Text("\(app.residuals.count) possible Bundle ID matches · \(selectedCount(for: app)) selected")
                                    .font(.caption2).foregroundStyle(Color.textTertiary)
                            }
                            Spacer()
                            Text(ByteCountFormatter.string(fromByteCount: app.sizeBytes, countStyle: .file))
                                .font(.caption.monospaced()).foregroundStyle(Color.textSecondary)
                            Button {
                                selectedApp = app
                                selectedResidualPaths.formIntersection(Set(app.residuals.map(\.path)))
                                showingConfirmation = true
                            } label: {
                                if isUninstalling {
                                    ProgressView().controlSize(.small)
                                } else {
                                    Text("Uninstall…")
                                }
                            }
                            .buttonStyle(.themeSecondary)
                            .disabled(isUninstalling || isLoading)
                        }
                        if !app.residuals.isEmpty {
                            DisclosureGroup("Review possible leftovers") {
                                ForEach(app.residuals) { residual in
                                    Toggle(isOn: residualSelection(for: residual)) {
                                        VStack(alignment: .leading, spacing: 4) {
                                            HStack(alignment: .top) {
                                                Text(residual.name).font(.caption.weight(.medium))
                                                Spacer()
                                                Text(residual.safetyLevel.title)
                                                    .font(.caption2.weight(.semibold))
                                                    .foregroundStyle(residual.safetyLevel == .safe ? Color.green : Color.orange)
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
                                    .padding(.vertical, 4)
                                }
                            }
                            .font(.caption)
                            .foregroundStyle(Color.textSecondary)
                        }
                    }
                    .padding(14)
                    Divider()
                }
            }
        }
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var orphanContainerList: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                VStack(alignment: .leading, spacing: 4) {
                    Text("Orphaned App Containers").font(.title2.bold()).foregroundStyle(Color.textPrimary)
                    Text("Manual review only: an app may be installed outside the standard folders.")
                        .font(.caption).foregroundStyle(Color.textSecondary)
                }
                Spacer()
                Button("Move Selected to Trash") { showingOrphanConfirmation = true }
                    .buttonStyle(.themeSecondary)
                    .disabled(selectedOrphanPaths.isEmpty || isLoading || isUninstalling)
            }
            if orphanContainers.isEmpty {
                Text(isLoading ? "Checking container metadata…" : "No possible orphan containers found.")
                    .font(.caption).foregroundStyle(Color.textSecondary).padding(12)
            } else {
                ForEach(orphanContainers) { container in
                    Toggle(isOn: orphanSelection(for: container)) {
                        VStack(alignment: .leading, spacing: 3) {
                            Text(container.bundleIdentifier).font(.caption.weight(.semibold)).foregroundStyle(Color.textPrimary)
                            Text(container.path)
                                .font(.system(.caption2, design: .monospaced))
                                .foregroundStyle(Color.textTertiary)
                                .textSelection(.enabled)
                            Text("Manual review · no matching app found in standard folders · \(ByteCountFormatter.string(fromByteCount: container.sizeBytes, countStyle: .file))")
                                .font(.caption2).foregroundStyle(Color.orange)
                        }
                    }
                    .toggleStyle(.checkbox)
                    Divider()
                }
            }
        }
        .padding(14)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private func refresh() async {
        isLoading = true
        defer { isLoading = false }
        let service = BeagleXApplicationService()
        let containerService = BeagleXOrphanContainerService()
        async let discoveredApps = portsManager.withOperationLog(
            "Find installed applications and Bundle ID leftovers",
            operation: { await service.discover() }
        )
        async let discoveredContainers = portsManager.withOperationLog(
            "Review application container metadata for possible orphans",
            operation: { await containerService.discover() }
        )
        applications = await discoveredApps
        orphanContainers = await discoveredContainers
        selectedOrphanPaths.formIntersection(Set(orphanContainers.map(\.path)))
        portsManager.appendConsoleLog("[Applications] Found \(applications.count) app(s) and \(orphanContainers.count) possible orphan container(s) for review.")
    }

    private func uninstallSelected() {
        guard let selectedApp else { return }
        guard !isUninstalling else { return }
        let selectedResiduals = selectedResidualPaths
        isUninstalling = true
        Task {
            defer { isUninstalling = false }
            do {
                try await portsManager.withOperationLog(
                    "Move \(selectedApp.name) and \(selectedResiduals.count) selected Library leftover(s) to Trash"
                ) {
                    try await BeagleXApplicationService().uninstall(
                        selectedApp,
                        residualPaths: selectedResiduals,
                        using: portsManager
                    )
                }
                portsManager.appendConsoleLog("[Applications] Uninstall flow finished for \(selectedApp.name).")
                automationManager.recordAction("Uninstall App", target: selectedApp.name, detail: "Moved the app and \(selectedResiduals.count) selected Library leftover(s) to Trash.")
                self.selectedApp = nil
                selectedResidualPaths = []
                await refresh()
            } catch {
                errorMessage = error.localizedDescription
                self.selectedApp = nil
                selectedResidualPaths = []
                await refresh()
            }
        }
    }

    private func moveSelectedOrphans() {
        let containers = orphanContainers.filter { selectedOrphanPaths.contains($0.path) }
        guard !containers.isEmpty, !isUninstalling else { return }
        isUninstalling = true
        Task {
            defer { isUninstalling = false }
            do {
                try await portsManager.withOperationLog("Move \(containers.count) reviewed orphan container(s) to Trash") {
                    var failures: [String] = []
                    for container in containers {
                        do {
                            try await BeagleXOrphanContainerService().moveToTrash(container, using: portsManager)
                        } catch {
                            failures.append("\(container.bundleIdentifier): \(error.localizedDescription)")
                        }
                    }
                    if !failures.isEmpty {
                        throw NSError(domain: "BeagleX.Uninstaller", code: 1, userInfo: [
                            NSLocalizedDescriptionKey: failures.joined(separator: "\n")
                        ])
                    }
                }
                automationManager.recordAction("Review Orphan Containers", target: "\(containers.count) container(s)", detail: "Moved reviewed user container directories to Trash.")
                selectedOrphanPaths.subtract(Set(containers.map(\.path)))
                await refresh()
            } catch {
                errorMessage = error.localizedDescription
                await refresh()
            }
        }
    }

    private func residualSelection(for residual: BeagleXAppResidual) -> Binding<Bool> {
        Binding(
            get: { selectedResidualPaths.contains(residual.path) },
            set: { isSelected in
                if isSelected { selectedResidualPaths.insert(residual.path) }
                else { selectedResidualPaths.remove(residual.path) }
            }
        )
    }

    private func selectedCount(for app: BeagleXManagedApp) -> Int {
        app.residuals.reduce(into: 0) { count, residual in
            if selectedResidualPaths.contains(residual.path) { count += 1 }
        }
    }

    private func orphanSelection(for container: BeagleXOrphanContainer) -> Binding<Bool> {
        Binding(
            get: { selectedOrphanPaths.contains(container.path) },
            set: { isSelected in
                if isSelected { selectedOrphanPaths.insert(container.path) }
                else { selectedOrphanPaths.remove(container.path) }
            }
        )
    }
}
