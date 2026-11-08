import SwiftUI

struct OrphanedLeftoversView: View {
    @EnvironmentObject private var portsManager: PortsManager

    @State private var applications: [BeagleXManagedApp] = []
    @State private var homebrewPackages: [HomebrewPackage] = []
    @State private var macPortsPackages: [Port] = []
    @State private var leftovers: [BeagleXOrphanFile] = []
    @State private var selectedApplicationIDs = Set<String>()
    @State private var selectedHomebrewIDs = Set<String>()
    @State private var selectedMacPortsIDs = Set<String>()
    @State private var selectedPaths = Set<String>()
    @State private var reviewApplications: [BeagleXManagedApp] = []
    @State private var searchText = ""
    @State private var showingAppReview = false
    @State private var showingHomebrewConfirmation = false
    @State private var showingMacPortsConfirmation = false
    @State private var showingLeftoverConfirmation = false
    @State private var isScanning = false
    @State private var isRemoving = false
    @State private var errorMessage: String?
    @State private var caskCatalog: [HomebrewCaskRelease] = []

    private var query: String {
        searchText.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private var visibleApplications: [BeagleXManagedApp] {
        applications.filter {
            query.isEmpty
                || $0.name.localizedCaseInsensitiveContains(query)
                || $0.bundleIdentifier.localizedCaseInsensitiveContains(query)
                || $0.path.localizedCaseInsensitiveContains(query)
        }
    }

    private var visibleHomebrewPackages: [HomebrewPackage] {
        homebrewPackages.filter {
            query.isEmpty
                || $0.name.localizedCaseInsensitiveContains(query)
                || $0.kind.rawValue.localizedCaseInsensitiveContains(query)
        }
    }

    private var visibleMacPortsPackages: [Port] {
        macPortsPackages.filter {
            query.isEmpty
                || $0.name.localizedCaseInsensitiveContains(query)
                || $0.version.localizedCaseInsensitiveContains(query)
        }
    }

    private var visibleLeftovers: [BeagleXOrphanFile] {
        leftovers.filter {
            query.isEmpty
                || $0.name.localizedCaseInsensitiveContains(query)
                || $0.bundleIdentifier.localizedCaseInsensitiveContains(query)
                || $0.path.localizedCaseInsensitiveContains(query)
        }
    }

    private var selectedCount: Int {
        selectedApplicationIDs.count
            + selectedHomebrewIDs.count
            + selectedMacPortsIDs.count
            + selectedPaths.count
    }

    var body: some View {
        VStack(spacing: 0) {
            header
            if isScanning && applications.isEmpty && homebrewPackages.isEmpty && macPortsPackages.isEmpty && leftovers.isEmpty {
                ProgressView("Scanning installed software and leftovers…")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if applications.isEmpty && homebrewPackages.isEmpty && macPortsPackages.isEmpty && leftovers.isEmpty {
                ContentUnavailableView(
                    "No Software or Leftovers Found",
                    systemImage: "sparkle.magnifyingglass",
                    description: Text("No removable applications, managed packages, or leftover files were found.")
                )
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                resultsList
            }
        }
        .background(Color.surfacePrimary)
        .task { await scan() }
        .sheet(isPresented: $showingAppReview, onDismiss: { reviewApplications = [] }) {
            ApplicationUninstallReviewSheet(applications: reviewApplications) {
                Task { await scan() }
            }
        }
        .confirmationDialog(
            "Uninstall \(selectedHomebrewIDs.count) Selected Homebrew Package(s)?",
            isPresented: $showingHomebrewConfirmation,
            titleVisibility: .visible
        ) {
            Button("Uninstall Homebrew Packages", role: .destructive) { uninstallSelectedHomebrew() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Homebrew uses its own uninstall records. Review remaining application data after the scan.")
        }
        .confirmationDialog(
            "Uninstall \(selectedMacPortsIDs.count) Selected MacPorts Port(s)?",
            isPresented: $showingMacPortsConfirmation,
            titleVisibility: .visible
        ) {
            Button("Uninstall MacPorts Ports", role: .destructive) { uninstallSelectedMacPorts() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("MacPorts removes the selected ports and their recorded build cache.")
        }
        .confirmationDialog(
            "Move \(selectedPaths.count) Selected Leftovers to Trash?",
            isPresented: $showingLeftoverConfirmation,
            titleVisibility: .visible
        ) {
            Button("Move to Trash", role: .destructive) { removeSelectedLeftovers() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Each selected path is rechecked before removal. Review every item because leftover folders can contain personal data.")
        }
        .alert("Removal failed.", isPresented: Binding(
            get: { errorMessage != nil },
            set: { if !$0 { errorMessage = nil } }
        )) {
            Button("OK", role: .cancel) { errorMessage = nil }
        } message: {
            Text(ApplicationLanguage.localizedString(errorMessage ?? ""))
        }
    }

    private var resultsList: some View {
        List {
            if !visibleApplications.isEmpty {
                Section("Installed Applications") {
                    ForEach(visibleApplications) { application in
                        Toggle(isOn: applicationSelection(for: application)) {
                            HStack(spacing: 12) {
                                Image(systemName: "app.fill")
                                    .font(.title3)
                                    .foregroundStyle(Color.brandPrimary)
                                    .frame(width: 30)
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
                                    Text("\(application.residuals.count) possible leftover(s) · \(ByteCountFormatter.string(fromByteCount: application.sizeBytes, countStyle: .file))")
                                        .font(.caption2)
                                        .foregroundStyle(Color.textSecondary)
                                }
                            }
                        }
                        .toggleStyle(.checkbox)
                        .disabled(isRemoving)
                    }
                }
            }

            if !visibleHomebrewPackages.isEmpty {
                Section("Homebrew Packages") {
                    ForEach(visibleHomebrewPackages, id: \.id) { package in
                        Toggle(isOn: homebrewSelection(for: package)) {
                            HStack {
                                Image(systemName: package.kind == .cask ? "app.dashed" : "terminal")
                                    .foregroundStyle(Color.brandPrimary)
                                    .frame(width: 24)
                                VStack(alignment: .leading, spacing: 3) {
                                    Text(package.name)
                                        .font(.subheadline.weight(.semibold))
                                        .foregroundStyle(Color.textPrimary)
                                    Text("Homebrew \(package.kind.rawValue) · Version \(package.version)")
                                        .font(.caption)
                                        .foregroundStyle(Color.textSecondary)
                                }
                            }
                        }
                        .toggleStyle(.checkbox)
                        .disabled(isRemoving)
                    }
                }
            }

            if !visibleMacPortsPackages.isEmpty {
                Section("MacPorts Packages") {
                    ForEach(visibleMacPortsPackages) { package in
                        Toggle(isOn: macPortsSelection(for: package)) {
                            HStack {
                                Image(systemName: "shippingbox")
                                    .foregroundStyle(Color.brandPrimary)
                                    .frame(width: 24)
                                VStack(alignment: .leading, spacing: 3) {
                                    Text(package.name)
                                        .font(.subheadline.weight(.semibold))
                                        .foregroundStyle(Color.textPrimary)
                                    Text("MacPorts · Version \(package.installedVersion ?? package.version)")
                                        .font(.caption)
                                        .foregroundStyle(Color.textSecondary)
                                }
                            }
                        }
                        .toggleStyle(.checkbox)
                        .disabled(isRemoving)
                    }
                }
            }

            if !visibleLeftovers.isEmpty {
                Section("Orphaned Leftovers") {
                    ForEach(visibleLeftovers) { leftover in
                        Toggle(isOn: leftoverSelection(for: leftover)) {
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
                        .disabled(isRemoving)
                    }
                }
            }
        }
        .listStyle(.inset(alternatesRowBackgrounds: true))
        .scrollContentBackground(.hidden)
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                VStack(alignment: .leading, spacing: 4) {
                    Text("Leftover Scanner")
                        .font(.title2.bold())
                        .foregroundStyle(Color.textPrimary)
                    Text("Review app leftovers, installed Homebrew and MacPorts packages, and orphaned files in the current user's Library.")
                        .font(.caption)
                        .foregroundStyle(Color.textSecondary)
                }
                Spacer()
                Button { Task { await scan() } } label: {
                    if isScanning { ProgressView().controlSize(.small) }
                    else { Label("Scan Software", systemImage: "magnifyingglass") }
                }
                .buttonStyle(.themeSecondary)
                .disabled(isScanning || isRemoving)
            }
            HStack(spacing: 10) {
                ThemedSearchField(placeholder: "Search software and leftovers", text: $searchText)
                    .frame(maxWidth: .infinity)
                Button("Select Visible") { selectVisibleItems() }
                    .buttonStyle(.themeSecondary)
                    .disabled(visibleItemCount == 0 || isRemoving)
                Menu {
                    if !selectedApplicationIDs.isEmpty {
                        Button("Review App Removal (\(selectedApplicationIDs.count))") {
                            openSelectedApplicationReview()
                        }
                    }
                    if !selectedHomebrewIDs.isEmpty {
                        Button("Uninstall Homebrew Packages (\(selectedHomebrewIDs.count))", role: .destructive) {
                            showingHomebrewConfirmation = true
                        }
                    }
                    if !selectedMacPortsIDs.isEmpty {
                        Button("Uninstall MacPorts Ports (\(selectedMacPortsIDs.count))", role: .destructive) {
                            showingMacPortsConfirmation = true
                        }
                    }
                    if !selectedPaths.isEmpty {
                        Button("Remove Leftovers (\(selectedPaths.count))", role: .destructive) {
                            showingLeftoverConfirmation = true
                        }
                    }
                } label: {
                    Label("Remove Selected", systemImage: "trash")
                    Text("(\(selectedCount))")
                }
                .buttonStyle(.themeAccent)
                .disabled(selectedCount == 0 || isScanning || isRemoving)
            }
        }
        .padding(24)
        .background(Color.surfacePrimary)
    }

    private var visibleItemCount: Int {
        visibleApplications.count + visibleHomebrewPackages.count + visibleMacPortsPackages.count + visibleLeftovers.count
    }

    private func applicationSelection(for item: BeagleXManagedApp) -> Binding<Bool> {
        Binding(
            get: { selectedApplicationIDs.contains(item.id) },
            set: { selected in
                if selected { selectedApplicationIDs.insert(item.id) }
                else { selectedApplicationIDs.remove(item.id) }
            }
        )
    }

    private func homebrewSelection(for item: HomebrewPackage) -> Binding<Bool> {
        Binding(
            get: { selectedHomebrewIDs.contains(item.id) },
            set: { selected in
                if selected { selectedHomebrewIDs.insert(item.id) }
                else { selectedHomebrewIDs.remove(item.id) }
            }
        )
    }

    private func macPortsSelection(for item: Port) -> Binding<Bool> {
        Binding(
            get: { selectedMacPortsIDs.contains(item.id) },
            set: { selected in
                if selected { selectedMacPortsIDs.insert(item.id) }
                else { selectedMacPortsIDs.remove(item.id) }
            }
        )
    }

    private func leftoverSelection(for item: BeagleXOrphanFile) -> Binding<Bool> {
        Binding(
            get: { selectedPaths.contains(item.path) },
            set: { selected in
                if selected { selectedPaths.insert(item.path) }
                else { selectedPaths.remove(item.path) }
            }
        )
    }

    private func selectVisibleItems() {
        selectedApplicationIDs.formUnion(visibleApplications.map(\.id))
        selectedHomebrewIDs.formUnion(visibleHomebrewPackages.map(\.id))
        selectedMacPortsIDs.formUnion(visibleMacPortsPackages.map(\.id))
        selectedPaths.formUnion(visibleLeftovers.map(\.path))
    }

    private func scan() async {
        guard !isScanning else { return }
        isScanning = true
        defer { isScanning = false }

        while portsManager.isInitializing {
            try? await Task.sleep(nanoseconds: 250_000_000)
            if Task.isCancelled { return }
        }
        await portsManager.refreshInstalledPortsInventory()
        await portsManager.refreshApplications()
        let scanned = await portsManager.withOperationLog("Scan installed software, package managers, and leftover files") {
            async let foundApplications = BeagleXApplicationService().discover()
            async let foundLeftovers = BeagleXOrphanFileService().discover()
            async let foundHomebrew = try? HomebrewPackageService().discover { line in
                Task { @MainActor in portsManager.appendConsoleLog(line) }
            }
            let (applications, leftovers, homebrew) = await (foundApplications, foundLeftovers, foundHomebrew)
            return (applications, leftovers, homebrew)
        } failureMessage: {
            $0.2 == nil ? "Unable to read the Homebrew package inventory." : nil
        }

        let discoveredHomebrew = scanned.2 ?? homebrewPackages
        if scanned.2 != nil {
            homebrewPackages = discoveredHomebrew
        }
        if discoveredHomebrew.contains(where: { $0.kind == .cask }) {
            if let loadedCatalog = try? await HomebrewCaskCatalog.load() {
                caskCatalog = loadedCatalog
            } else {
                portsManager.appendConsoleLog("[OSXClear] Homebrew Cask metadata is unavailable; installed app ownership could not be confirmed for every Cask.")
            }
        }

        let macPorts = Self.uniqueInstalledPorts(portsManager.installedPorts)
        let homebrewCaskTokens = Set(discoveredHomebrew.filter { $0.kind == .cask }.map(\.name))
            .union(portsManager.installedHomebrewCaskTokens)
        let managerApplications = portsManager.installedApplications
        let catalog = caskCatalog
        let managedPaths = await Task.detached(priority: .utility) {
            Set(managerApplications.compactMap { application -> String? in
                if application.portName != nil { return application.path }
                guard let cask = HomebrewCaskCatalog.match(for: application, in: catalog),
                      homebrewCaskTokens.contains(cask.token) else { return nil }
                return application.path
            })
        }.value

        applications = scanned.0.filter { !managedPaths.contains($0.path) }
        leftovers = scanned.1
        homebrewPackages = discoveredHomebrew.sorted {
            if $0.kind != $1.kind { return $0.kind == .cask }
            return $0.name.localizedStandardCompare($1.name) == .orderedAscending
        }
        macPortsPackages = macPorts
        selectedApplicationIDs.formIntersection(Set(applications.map(\.id)))
        selectedHomebrewIDs.formIntersection(Set(homebrewPackages.map(\.id)))
        selectedMacPortsIDs.formIntersection(Set(macPortsPackages.map(\.id)))
        selectedPaths.formIntersection(Set(leftovers.map(\.path)))
        portsManager.appendConsoleLog(
            "[OSXClear] Found \(applications.count) removable app(s), \(homebrewPackages.count) Homebrew package(s), \(macPortsPackages.count) MacPorts port(s), and \(leftovers.count) reviewable orphan candidate(s)."
        )
    }

    private static func uniqueInstalledPorts(_ ports: [Port]) -> [Port] {
        Dictionary(grouping: ports.filter(\.isInstalled), by: \.name)
            .compactMap { name, versions in
                guard let port = versions.first else { return nil }
                return Port(
                    name: name,
                    version: port.installedVersion ?? port.version,
                    isInstalled: true,
                    installedVersion: port.installedVersion ?? port.version
                )
            }
            .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    private func openSelectedApplicationReview() {
        reviewApplications = applications.filter { selectedApplicationIDs.contains($0.id) }
        guard !reviewApplications.isEmpty else { return }
        showingAppReview = true
    }

    private func uninstallSelectedHomebrew() {
        let selected = homebrewPackages.filter { selectedHomebrewIDs.contains($0.id) }
        guard !selected.isEmpty, !isRemoving else { return }
        let targetIDs = Set(selected.map(\.id))
        isRemoving = true
        Task {
            defer { isRemoving = false }
            for package in selected {
                await portsManager.withOperationLog("Uninstall Homebrew \(package.kind.rawValue) \(package.name)") {
                    if package.kind == .cask {
                        await portsManager.uninstallHomebrewCask(package.name)
                    } else {
                        await portsManager.uninstallHomebrewFormula(package.name)
                    }
                }
            }
            await scan()
            if !targetIDs.isDisjoint(with: Set(homebrewPackages.map(\.id))) {
                errorMessage = "Some selected Homebrew packages remain installed. Review the operation log for details."
            }
        }
    }

    private func uninstallSelectedMacPorts() {
        let selected = macPortsPackages.filter { selectedMacPortsIDs.contains($0.id) }
        guard !selected.isEmpty, !isRemoving else { return }
        let targetIDs = Set(selected.map(\.id))
        isRemoving = true
        Task {
            defer { isRemoving = false }
            await portsManager.withOperationLog("Uninstall \(selected.count) selected MacPorts port(s)") {
                await portsManager.uninstallPorts(selected)
            }
            await scan()
            if !targetIDs.isDisjoint(with: Set(macPortsPackages.map(\.id))) {
                errorMessage = "Some selected MacPorts ports remain installed. Review the operation log for details."
            }
        }
    }

    private func removeSelectedLeftovers() {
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
