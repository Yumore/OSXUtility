import SwiftUI

struct ApplicationUninstallReviewSheet: View {
    @EnvironmentObject private var portsManager: PortsManager
    @EnvironmentObject private var automationManager: BeagleXAutomationManager
    @Environment(\.dismiss) private var dismiss

    let applications: [BeagleXManagedApp]
    let onComplete: () -> Void

    @State private var selectedResidualPaths: [String: Set<String>] = [:]
    @State private var showingConfirmation = false
    @State private var isUninstalling = false
    @State private var errorMessage: String?

    private var selectedResidualCount: Int {
        selectedResidualPaths.values.reduce(0) { $0 + $1.count }
    }

    private var uninstallDialogTitle: LocalizedStringKey {
        applications.count == 1
            ? "Uninstall \(applications.first?.name ?? "application")?"
            : "Uninstall \(applications.count) Apps"
    }

    var body: some View {
        VStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 6) {
                Text(LocalizedStringKey(applications.count == 1 ? "Review App Removal" : "Review App Removals"))
                    .font(.title2.bold())
                    .foregroundStyle(Color.textPrimary)
                Text("Choose any application leftovers to move to Trash with the app.")
                    .font(.caption)
                    .foregroundStyle(Color.textSecondary)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(24)

            ScrollView {
                LazyVStack(spacing: 12) {
                    ForEach(applications) { application in
                        applicationReview(application)
                    }
                }
                .padding(.horizontal, 24)
                .padding(.bottom, 20)
            }

            Divider()

            HStack {
                Text("Selected leftovers: \(selectedResidualCount)")
                    .font(.caption)
                    .foregroundStyle(Color.textSecondary)
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .buttonStyle(.themeSecondary)
                    .disabled(isUninstalling)
                Button {
                    showingConfirmation = true
                } label: {
                    if isUninstalling {
                        ProgressView().controlSize(.small)
                    } else {
                        Label("Move to Trash", systemImage: "trash")
                    }
                }
                .buttonStyle(.themeAccent)
                .disabled(applications.isEmpty || isUninstalling)
            }
            .padding(20)
        }
        .frame(minWidth: 680, minHeight: 500)
        .background(Color.surfacePrimary)
        .confirmationDialog(
            uninstallDialogTitle,
            isPresented: $showingConfirmation,
            titleVisibility: .visible
        ) {
            Button("Move to Trash", role: .destructive) {
                uninstallReviewedApplications()
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Selected applications and reviewed leftovers will move to Trash. Application support, preferences, and sandbox data may contain user-created files.")
        }
        .alert("Uninstall incomplete", isPresented: Binding(
            get: { errorMessage != nil },
            set: { if !$0 { errorMessage = nil } }
        )) {
            Button("OK", role: .cancel) { errorMessage = nil }
        } message: {
            Text(ApplicationLanguage.localizedString(errorMessage ?? ""))
        }
    }

    private func applicationReview(_ application: BeagleXManagedApp) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 12) {
                Image(systemName: "app.fill")
                    .font(.title2)
                    .foregroundStyle(Color.brandPrimary)
                    .frame(width: 34)
                VStack(alignment: .leading, spacing: 3) {
                    Text(application.name)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(Color.textPrimary)
                    Text("\(application.bundleIdentifier) · Version \(application.version)")
                        .font(.caption)
                        .foregroundStyle(Color.textSecondary)
                    Text(application.path)
                        .font(.system(.caption2, design: .monospaced))
                        .foregroundStyle(Color.textTertiary)
                        .lineLimit(1)
                        .textSelection(.enabled)
                }
                Spacer()
                Text(ByteCountFormatter.string(fromByteCount: application.sizeBytes, countStyle: .file))
                    .font(.caption.monospaced())
                    .foregroundStyle(Color.textSecondary)
            }

            if application.residuals.isEmpty {
                Text("No known application leftovers were found in the scanned user Library locations.")
                    .font(.caption)
                    .foregroundStyle(Color.textSecondary)
                    .padding(.leading, 46)
            } else {
                DisclosureGroup("Review \(application.residuals.count) possible leftover(s)") {
                    VStack(alignment: .leading, spacing: 10) {
                        ForEach(application.residuals) { residual in
                            Toggle(isOn: residualSelection(residual, for: application)) {
                                VStack(alignment: .leading, spacing: 3) {
                                    HStack {
                                        Text(ApplicationLanguage.localizedString(residual.name))
                                            .font(.caption.weight(.medium))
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
                .padding(.leading, 46)
            }
        }
        .padding(14)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 12))
    }

    private func residualSelection(
        _ residual: BeagleXAppResidual,
        for application: BeagleXManagedApp
    ) -> Binding<Bool> {
        Binding(
            get: { selectedResidualPaths[application.id, default: []].contains(residual.path) },
            set: { selected in
                if selected { selectedResidualPaths[application.id, default: []].insert(residual.path) }
                else { selectedResidualPaths[application.id, default: []].remove(residual.path) }
            }
        )
    }

    private func uninstallReviewedApplications() {
        guard !applications.isEmpty, !isUninstalling else { return }
        isUninstalling = true
        let service = BeagleXApplicationService()
        Task {
            defer { isUninstalling = false }
            var failures: [String] = []
            for application in applications {
                let residualPaths = selectedResidualPaths[application.id, default: []]
                do {
                    try await portsManager.withOperationLog(
                        "Move \(application.name) and \(residualPaths.count) reviewed leftover(s) to Trash"
                    ) {
                        _ = try await service.uninstall(
                            application,
                            residualPaths: residualPaths,
                            using: portsManager
                        )
                    }
                    automationManager.recordAction(
                        "Uninstall App",
                        target: application.name,
                        detail: "Moved the app and \(residualPaths.count) reviewed leftover(s) to Trash."
                    )
                } catch {
                    failures.append("\(application.name): \(error.localizedDescription)")
                }
            }

            onComplete()
            if failures.isEmpty {
                dismiss()
            } else {
                errorMessage = failures.joined(separator: "\n")
            }
        }
    }
}
