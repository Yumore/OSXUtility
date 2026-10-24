import SwiftUI

struct BeagleXUninstallerView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @EnvironmentObject private var automationManager: BeagleXAutomationManager
    @State private var applications: [BeagleXManagedApp] = []
    @State private var selectedApp: BeagleXManagedApp?
    @State private var includeLeftovers = false
    @State private var showingConfirmation = false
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
            Toggle("Also move user Library leftovers to Trash", isOn: $includeLeftovers)
            Button("Move App to Trash", role: .destructive) { uninstallSelected() }
            Button("Cancel", role: .cancel) { selectedApp = nil }
        } message: {
            Text("The app and selected leftovers will be moved to Trash. System apps are excluded.")
        }
        .alert("Uninstall Failed", isPresented: Binding(get: { errorMessage != nil }, set: { if !$0 { errorMessage = nil } })) {
            Button("OK", role: .cancel) { errorMessage = nil }
        } message: { Text(errorMessage ?? "") }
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
                    HStack(spacing: 12) {
                        Image(systemName: "app.fill").font(.title2).foregroundStyle(Color.brandPrimary)
                        VStack(alignment: .leading, spacing: 4) {
                            Text(app.name).font(.subheadline.weight(.semibold)).foregroundStyle(Color.textPrimary)
                            Text("\(app.bundleIdentifier) · \(app.version)")
                                .font(.caption).foregroundStyle(Color.textSecondary)
                            Text(app.path).font(.system(.caption2, design: .monospaced)).foregroundStyle(Color.textTertiary).lineLimit(1)
                            Text("\(app.leftoverPaths.count) possible leftover item(s)")
                                .font(.caption2).foregroundStyle(Color.textTertiary)
                        }
                        Spacer()
                        Text(ByteCountFormatter.string(fromByteCount: app.sizeBytes, countStyle: .file))
                            .font(.caption.monospaced()).foregroundStyle(Color.textSecondary)
                        Button {
                            selectedApp = app
                            includeLeftovers = false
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
                    .padding(14)
                    Divider()
                }
            }
        }
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private func refresh() async {
        isLoading = true
        defer { isLoading = false }
        applications = await portsManager.withOperationLog(
            "Find installed applications and Library leftovers",
            operation: { await BeagleXApplicationService().discover() }
        )
        portsManager.appendConsoleLog("[BeagleX] Found \(applications.count) application(s) for review.")
    }

    private func uninstallSelected() {
        guard let selectedApp else { return }
        guard !isUninstalling else { return }
        isUninstalling = true
        Task {
            defer { isUninstalling = false }
            do {
                try await portsManager.withOperationLog(
                    "Move \(selectedApp.name) and \(includeLeftovers ? "selected" : "no") Library leftovers to Trash"
                ) {
                    try await BeagleXApplicationService().uninstall(
                        selectedApp,
                        includeLeftovers: includeLeftovers,
                        using: portsManager
                    )
                }
                portsManager.appendConsoleLog("[BeagleX] Moved \(selectedApp.name) to Trash.")
                automationManager.recordAction("Uninstall App", target: selectedApp.name, detail: includeLeftovers ? "Moved the app and selected user Library leftovers to Trash." : "Moved the app to Trash.")
                self.selectedApp = nil
                await refresh()
            } catch {
                errorMessage = error.localizedDescription
                self.selectedApp = nil
            }
        }
    }
}
