import SwiftUI

struct HomebrewPackagesView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @State private var packages: [HomebrewPackage] = []
    @State private var selectedKind: HomebrewPackage.Kind? = nil
    @State private var selectedPackageIDs = Set<String>()
    @State private var pendingUninstall: [HomebrewPackage] = []
    @State private var showingConfirmation = false
    @State private var searchText = ""
    @State private var removeCaskLeftovers = false
    @State private var isLoading = false
    @State private var isUninstalling = false
    @State private var errorMessage: String?

    private var visiblePackages: [HomebrewPackage] {
        let query = searchText.trimmingCharacters(in: .whitespacesAndNewlines)
        return packages.filter { package in
            (selectedKind == nil || package.kind == selectedKind)
                && (query.isEmpty || package.name.localizedCaseInsensitiveContains(query))
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            header
            List(visiblePackages) { package in
                packageRow(package)
            }
            .listStyle(.inset(alternatesRowBackgrounds: true))
            .scrollContentBackground(.hidden)
            .background(Color.surfacePrimary)
        }
        .background(Color.surfacePrimary)
        .task { await refresh() }
        .confirmationDialog(
            "Uninstall \(pendingUninstall.count) Homebrew Packages?",
            isPresented: $showingConfirmation,
            titleVisibility: .visible
        ) {
            Button("Batch Uninstall", role: .destructive) { uninstall(pendingUninstall) }
            Button("Cancel", role: .cancel) { pendingUninstall = [] }
        } message: {
            Text("Homebrew will remove the selected packages. Cask-associated files are included only when the --zap option is enabled.")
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
                    Text("Homebrew")
                        .font(.title2.bold())
                        .foregroundStyle(Color.textPrimary)
                    Text("Install Homebrew from brew.sh to manage command-line packages and casks here.")
                        .font(.caption)
                        .foregroundStyle(Color.textSecondary)
                }
                Spacer()
                Button {
                    Task { await refresh() }
                } label: {
                    if isLoading { ProgressView().controlSize(.small) }
                    else { Label("Refresh", systemImage: "arrow.clockwise") }
                }
                .buttonStyle(.themeSecondary)
                .disabled(isLoading || isUninstalling)
            }
            HStack(spacing: 10) {
                ThemedSearchField(placeholder: "Search installed packages", text: $searchText)
                    .frame(maxWidth: .infinity)
                Picker("Package Type", selection: $selectedKind) {
                    Text("All").tag(HomebrewPackage.Kind?.none)
                    ForEach(HomebrewPackage.Kind.allCases) { kind in
                        Text(ApplicationLanguage.localizedString(kind.rawValue)).tag(Optional(kind))
                    }
                }
                .fixedSize()
                Toggle("Also remove configuration & leftover files (--zap)", isOn: $removeCaskLeftovers)
                    .toggleStyle(.checkbox)
                    .fixedSize()
                Button {
                    pendingUninstall = packages.filter { selectedPackageIDs.contains($0.id) }
                    showingConfirmation = !pendingUninstall.isEmpty
                } label: {
                    Label("Batch Uninstall", systemImage: "trash")
                    Text("(\(selectedPackageIDs.count))")
                }
                .buttonStyle(.themeAccent)
                .disabled(selectedPackageIDs.isEmpty || isLoading || isUninstalling)
            }
        }
        .padding(.horizontal, 24)
        .padding(.vertical, 18)
        .background(Color.surfacePrimary)
    }

    private func packageRow(_ package: HomebrewPackage) -> some View {
        HStack(spacing: 12) {
            Toggle(isOn: selection(for: package)) { EmptyView() }
                .labelsHidden()
                .toggleStyle(.checkbox)
                .accessibilityLabel("Select \(package.name)")
            Image(systemName: package.kind == .cask ? "macwindow" : "shippingbox")
                .foregroundStyle(Color.brandPrimary)
                .frame(width: 28)
            VStack(alignment: .leading, spacing: 3) {
                Text(package.name)
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(Color.textPrimary)
                Text("\(ApplicationLanguage.localizedString(package.kind.rawValue)) · \(package.version.isEmpty ? "Unknown Version" : package.version)")
                    .font(.caption)
                    .foregroundStyle(Color.textSecondary)
            }
            Spacer()
            Button("Uninstall") { uninstall([package]) }
                .buttonStyle(.themeSecondary)
                .disabled(isLoading || isUninstalling)
        }
        .padding(.vertical, 5)
    }

    private func selection(for package: HomebrewPackage) -> Binding<Bool> {
        Binding(
            get: { selectedPackageIDs.contains(package.id) },
            set: { selected in
                if selected { selectedPackageIDs.insert(package.id) }
                else { selectedPackageIDs.remove(package.id) }
            }
        )
    }

    private func refresh() async {
        guard !isLoading else { return }
        isLoading = true
        defer { isLoading = false }
        portsManager.appendConsoleLog("[操作] 加载已安装 Homebrew Cask 和 Formulae：开始")
        let service = HomebrewPackageService()
        do {
            packages = try await service.discover { [weak portsManager] line in
                guard !line.isEmpty else { return }
                Task { @MainActor [weak portsManager] in
                    portsManager?.appendConsoleLog("[Homebrew] \(line)")
                }
            }
            selectedPackageIDs.formIntersection(Set(packages.map(\.id)))
            portsManager.appendConsoleLog("[操作] 加载已安装 Homebrew Cask 和 Formulae：完成，共 \(packages.count) 项")
        } catch {
            packages = []
            errorMessage = error.localizedDescription
            portsManager.appendConsoleLog("[操作] 加载已安装 Homebrew 软件包：失败，\(error.localizedDescription)")
        }
    }

    private func uninstall(_ selectedPackages: [HomebrewPackage]) {
        guard !selectedPackages.isEmpty, !isUninstalling else { return }
        isUninstalling = true
        Task {
            defer {
                isUninstalling = false
                pendingUninstall = []
            }
            var failures: [String] = []
            for package in selectedPackages {
                portsManager.lastError = nil
                if package.kind == .cask {
                    await portsManager.uninstallHomebrewCask(package.name, zap: removeCaskLeftovers)
                } else {
                    await portsManager.uninstallHomebrewFormula(package.name)
                }
                if let message = portsManager.lastError {
                    failures.append("\(package.name): \(message)")
                    portsManager.lastError = nil
                }
            }
            await refresh()
            if !failures.isEmpty { errorMessage = failures.joined(separator: "\n") }
        }
    }
}
