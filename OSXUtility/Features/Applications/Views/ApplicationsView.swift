import AppKit
import FinderSync
import SwiftUI

struct ApplicationsView: View {
    private enum FilterOption: String, CaseIterable, Identifiable {
        case all
        case macPorts
        case homeBrew
        case appStore
        case repoStore
        case updates

        var id: Self { self }

        var source: ApplicationsSourceSearchService.Source? {
            switch self {
            case .all: .all
            case .macPorts: .macPorts
            case .homeBrew: .homeBrew
            case .appStore: .appStore
            case .repoStore: .repoStore
            case .updates: nil
            }
        }

        var title: String {
            switch self {
            case .all: "All"
            case .macPorts: "MacPorts"
            case .homeBrew: "HomeBrew"
            case .appStore: "App Store"
            case .repoStore: "Repo Store"
            case .updates: "Update"
            }
        }
    }

    private enum SheetRoute: String, Identifiable {
        case uninstallReview
        case homebrew
        case uninstallHistory

        var id: String { rawValue }
    }

    @EnvironmentObject private var portsManager: PortsManager
    @EnvironmentObject private var finderUninstallCoordinator: FinderUninstallCoordinator
    @StateObject private var collectionStore = ApplicationCollectionStore()
    @SceneStorage("applications.searchText") private var searchText = ""
    @SceneStorage("applications.selectedSource") private var selectedSourceRaw = ApplicationsSourceSearchService.Source.all.rawValue
    @State private var selectedResultID: String?
    @State private var remoteResults: [ApplicationsSourceSearchService.Result] = []
    @State private var caskCatalog: [HomebrewCaskRelease] = []
    @State private var searchMessage = ""
    @State private var errorMessage = ""
    @State private var isRefreshingList = false
    @State private var applicationSizes: [String: Int64] = [:]
    @State private var loadingApplicationSizes: Set<String> = []
    @State private var applicationIcons: [String: NSImage] = [:]
    @State private var matchedCasksByApplicationPath: [String: HomebrewCaskRelease] = [:]
    @State private var installedApplicationsGeneration = 0
    @State private var reviewApplications: [BeagleXManagedApp] = []
    @State private var isPreparingUninstallReview = false
    @State private var presentedSheet: SheetRoute?
    @State private var queuedUninstallReviewPaths = Set<String>()
    @State private var preparingUninstallPaths = Set<String>()
    @State private var selectedApplicationPaths = Set<String>()
    @SceneStorage("applications.selectedCollectionID") private var selectedCollectionID = "all"
    @State private var pendingCollectionApplicationKeys = Set<String>()
    @State private var newCollectionName = ""
    @State private var isShowingCollectionPrompt = false

    private let uninstaller = BeagleXApplicationService()

    private var query: String {
        searchText.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private var selectedFilter: FilterOption {
        FilterOption(rawValue: selectedSourceRaw) ?? .all
    }

    private var selectedSource: ApplicationsSourceSearchService.Source {
        selectedFilter.source ?? .all
    }

    private var selectedFilterBinding: Binding<FilterOption> {
        Binding(
            get: { selectedFilter },
            set: { selectedSourceRaw = $0.rawValue }
        )
    }

    private var sourceFilters: [FilterOption] {
        FilterOption.allCases
    }

    private var localResults: [ApplicationsSourceSearchService.Result] {
        portsManager.installedApplications.compactMap { application in
            let source = source(for: application)
            guard selectedFilter == .all || selectedFilter == .updates || selectedFilter.source == source else { return nil }
            let cask = matchedCasksByApplicationPath[application.path]
            let isManagedByHomebrew = cask.map { portsManager.isHomebrewCaskInstalled($0.token) } ?? false
            return ApplicationsSourceSearchService.Result(
                id: "local:\(application.path)",
                source: source,
                name: application.name,
                subtitle: application.path,
                version: application.bundleVersion,
                bundleIdentifier: application.bundleIdentifier,
                packageIdentifier: application.portName ?? (isManagedByHomebrew ? cask?.token : nil),
                actionURL: application.sparkleFeedURL,
                sourceInstalled: true,
                installedApplication: application
            )
        }
    }

    private var visibleResults: [ApplicationsSourceSearchService.Result] {
        let results: [ApplicationsSourceSearchService.Result]
        if selectedFilter == .updates {
            results = localResults.filter { result in
                guard availableUpdate(for: result) != nil else { return false }
                guard !query.isEmpty else { return true }
                return [result.name, result.subtitle, result.bundleIdentifier, result.packageIdentifier]
                    .compactMap { $0 }
                    .contains { $0.localizedStandardContains(query) }
            }
        } else {
            results = query.isEmpty ? localResults : remoteResults
        }
        guard let collection = selectedCollection else { return results }
        return results.filter { result in
            guard let key = collectionKey(for: result) else { return false }
            return collection.applicationKeys.contains(key)
        }
    }

    private var selectedCollection: ApplicationCollection? {
        guard let id = UUID(uuidString: selectedCollectionID) else { return nil }
        return collectionStore.collections.first { $0.id == id }
    }

    private var selectedApplicationCollectionKeys: Set<String> {
        Set(portsManager.installedApplications.compactMap { application in
            guard selectedApplicationPaths.contains(application.path) else { return nil }
            return application.bundleIdentifier ?? application.path
        })
    }

    private var selectedResult: ApplicationsSourceSearchService.Result? {
        visibleResults.first { $0.id == selectedResultID }
    }

    private var searchTaskID: String {
        "\(selectedFilter.rawValue)|\(query)"
    }

    private var isApplicationOperationBusy: Bool {
        isRefreshingList
            || portsManager.isCheckingApplicationUpdates
            || portsManager.isUpgradingApplications
            || portsManager.state.isLoading
            || portsManager.isRefreshingApplications
    }

    private var applicationUpdatesNeedRefresh: Bool {
        guard let checkedAt = portsManager.applicationUpdatesCheckedAt else { return true }
        return Date().timeIntervalSince(checkedAt) >= 15 * 60
    }

    var body: some View {
        applicationBrowser
            .background(Color.surfacePrimary)
            .navigationTitle(Text(ApplicationLanguage.localizedString("Applications")))
            .task {
                await loadHomebrewCatalog()
                await refreshCaskMatches()
                if applicationUpdatesNeedRefresh {
                    Task { await checkSoftwareUpdatesWhenReady() }
                } else if portsManager.installedApplications.isEmpty {
                    await portsManager.refreshApplications()
                }
            }
            .task(id: searchTaskID) {
                await searchSources()
            }
            .onChange(of: portsManager.installedApplications) { _, _ in
                updateRemoteInstalledMatches()
            }
            .onChange(of: selectedSourceRaw) { _, rawValue in
                guard FilterOption(rawValue: rawValue) == .updates,
                      applicationUpdatesNeedRefresh else { return }
                Task { await checkSoftwareUpdatesWhenReady() }
            }
            .onChange(of: portsManager.installedHomebrewCaskTokens) { _, tokens in
                remoteResults = remoteResults.map { result in
                    guard result.source == .homeBrew,
                          let token = result.packageIdentifier else { return result }
                    return result.withSourceInstalled(tokens.contains(token))
                }
            }
            .onChange(of: selectedResult) { _, result in
                if let application = result?.installedApplication {
                    loadApplicationSize(for: application)
                }
            }
            .onReceive(portsManager.$lastError.compactMap { $0 }) { message in
                errorMessage = message
            }
            .alert("Application Operation Failed", isPresented: errorAlertPresented) {
                Button("OK", role: .cancel) {
                    errorMessage = ""
                    portsManager.lastError = nil
                }
            } message: {
                Text(ApplicationLanguage.localizedString(errorMessage))
            }
            .sheet(item: $presentedSheet, onDismiss: {
                reviewApplications = []
            }) { route in
                switch route {
                case .uninstallReview:
                    ApplicationUninstallReviewSheet(applications: reviewApplications) {
                        selectedResultID = nil
                        Task { await portsManager.refreshApplications() }
                    }
                case .homebrew:
                    HomebrewPackagesView()
                        .frame(minWidth: 760, minHeight: 520)
                case .uninstallHistory:
                    RecentlyUninstalledView()
                        .frame(minWidth: 760, minHeight: 520)
                }
            }
            .onChange(of: finderUninstallCoordinator.request?.id) { _, requestID in
                guard requestID != nil else { return }
                Task { await handleFinderRequest() }
            }
            .task {
                guard finderUninstallCoordinator.request != nil else { return }
                await handleFinderRequest()
            }
    }

    private var errorAlertPresented: Binding<Bool> {
        Binding(
            get: { !errorMessage.isEmpty },
            set: { if !$0 { errorMessage = "" } }
        )
    }

    @ViewBuilder
    private var applicationBrowser: some View {
        if let result = selectedResult {
            applicationDetails(for: result)
        } else {
            applicationList
        }
    }

    private var applicationList: some View {
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                ThemedSearchField(placeholder: "Search applications and packages...", text: $searchText)
                    .frame(maxWidth: .infinity)
                    .layoutPriority(1)

                Picker("Filter", selection: selectedFilterBinding) {
                    ForEach(sourceFilters) { filter in
                        Text(ApplicationLanguage.localizedString(filter.title)).tag(filter)
                    }
                }
                .pickerStyle(.menu)
                .fixedSize()

                if !selectedApplicationPaths.isEmpty {
                    Button {
                        Task { await prepareUninstallReview(for: Array(selectedApplicationPaths)) }
                    } label: {
                        HStack(spacing: 6) {
                            Label("Batch Uninstall", systemImage: "trash")
                            Text("(\(selectedApplicationPaths.count))")
                        }
                    }
                    .buttonStyle(.themeAccent)
                    .disabled(isPreparingUninstallReview)
                }

                Menu {
                    Button {
                        Task { await refreshApplicationsList() }
                    } label: {
                        Label("Check for Updates", systemImage: "arrow.clockwise")
                    }
                    Divider()
                    Button {
                        presentedSheet = .homebrew
                    } label: {
                        Label("Homebrew", systemImage: "shippingbox")
                    }
                    Button {
                        presentedSheet = .uninstallHistory
                    } label: {
                        Label("Recently Uninstalled", systemImage: "clock.arrow.circlepath")
                    }
                    Divider()
                    Button {
                        FIFinderSyncController.showExtensionManagementInterface()
                    } label: {
                        Label("Finder Uninstall Menu…", systemImage: "cursorarrow.click")
                    }
                    Divider()
                    Button {
                        pendingCollectionApplicationKeys = selectedApplicationCollectionKeys
                        newCollectionName = ""
                        isShowingCollectionPrompt = true
                    } label: {
                        Label("New Collection…", systemImage: "folder.badge.plus")
                    }
                } label: {
                    Image(systemName: "ellipsis.circle")
                }
                .buttonStyle(.themeSecondary)
                .help("More software management options")

                if selectedFilter == .updates {
                    Button {
                        let selectedApplications = visibleResults.compactMap(\.installedApplication)
                        Task { await portsManager.upgradeAvailableApplications(selectedApplications) }
                    } label: {
                        HStack(spacing: 7) {
                            if isApplicationOperationBusy {
                                ProgressView()
                                    .controlSize(.small)
                                    .frame(width: 16, height: 16)
                            } else {
                                Image(systemName: "arrow.up.circle")
                                    .frame(width: 16, height: 16)
                            }
                            Text("Update All")
                        }
                        .frame(height: 20)
                    }
                    .buttonStyle(.themeAccent)
                    .frame(height: 36)
                    .help("Upgrade all software with available updates")
                    .disabled(isApplicationOperationBusy || visibleResults.isEmpty)
                } else {
                    Button {
                        Task { await refreshApplicationsList() }
                    } label: {
                        HStack(spacing: 7) {
                            if isApplicationOperationBusy {
                                ProgressView()
                                    .controlSize(.small)
                                    .frame(width: 16, height: 16)
                            } else {
                                Image(systemName: "arrow.clockwise")
                                    .frame(width: 16, height: 16)
                            }
                            Text("Refresh")
                        }
                        .frame(height: 20)
                    }
                    .buttonStyle(.themeSecondary)
                    .frame(height: 36)
                    .help("Refresh applications and check for updates")
                    .disabled(isApplicationOperationBusy)
                }
            }
            .panelHeaderStyle()

            collectionTabs

            if selectedFilter == .updates
                && (portsManager.isCheckingApplicationUpdates
                    || portsManager.isInitializing
                    || portsManager.isRefreshingApplications) {
                ProgressView("Checking software updates...")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(Color.surfacePrimary)
            } else if (portsManager.isInitializing || portsManager.isRefreshingApplications)
                && portsManager.installedApplications.isEmpty
                && query.isEmpty {
                ProgressView("Scanning applications...")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(Color.surfacePrimary)
            } else if !query.isEmpty && searchMessage == "Searching..." {
                ProgressView("Searching selected sources...")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(Color.surfacePrimary)
            } else if visibleResults.isEmpty {
                ContentUnavailableView {
                    Label(ApplicationLanguage.localizedString(emptyTitle), systemImage: "app.dashed")
                } description: {
                    Text(ApplicationLanguage.localizedString(emptyDescription))
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Color.surfacePrimary)
            } else {
                List(selection: $selectedResultID) {
                    ForEach(visibleResults) { result in
                        applicationRow(result)
                            .tag(result.id)
                            .task(id: result.installedApplication?.path) {
                                await loadApplicationIcon(for: result)
                            }
                    }
                }
                .listStyle(.inset(alternatesRowBackgrounds: true))
                .scrollContentBackground(.hidden)
                .background(Color.surfacePrimary)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.surfacePrimary)
        .alert("New Collection", isPresented: $isShowingCollectionPrompt) {
            TextField("Collection name", text: $newCollectionName)
            Button("Create") { createCollection() }
            Button("Cancel", role: .cancel) {
                pendingCollectionApplicationKeys = []
                newCollectionName = ""
            }
        } message: {
            Text("Collections only organize apps — they never change what's installed.")
        }
    }

    @ViewBuilder
    private var collectionTabs: some View {
        if !collectionStore.collections.isEmpty {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    collectionTab("All Applications", id: "all")
                    ForEach(collectionStore.collections) { collection in
                        collectionTab(collection.name, id: collection.id.uuidString)
                            .contextMenu {
                                Button("Delete Collection", role: .destructive) {
                                    collectionStore.delete(collection.id)
                                    if selectedCollectionID == collection.id.uuidString {
                                        selectedCollectionID = "all"
                                    }
                                    portsManager.appendConsoleLog("[Collections] Deleted collection \(collection.name).")
                                }
                            }
                    }
                }
                .padding(.horizontal, 24)
                .padding(.vertical, 8)
            }
            .background(Color.surfacePrimary)
        }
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

    private func applicationRow(_ result: ApplicationsSourceSearchService.Result) -> some View {
        HStack(spacing: 12) {
            appIcon(for: result)
                .resizable()
                .frame(width: 38, height: 38)

            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 8) {
                    Text(result.name)
                        .font(.headline)
                        .foregroundStyle(Color.textPrimary)
                        .lineLimit(1)
                    if let path = result.installedApplication?.path,
                       let percentage = portsManager.applicationUpdateProgress[path] {
                        Text("\(percentage)%")
                            .font(.caption.monospacedDigit().weight(.semibold))
                            .foregroundStyle(Color.brandAccent)
                            .accessibilityLabel("Download progress \(percentage) percent")
                    } else if let percentage = portsManager.repositoryApplicationInstallProgress[result.id] {
                        if percentage < 100 {
                            Text("\(percentage)%")
                                .font(.caption.monospacedDigit().weight(.semibold))
                                .foregroundStyle(Color.brandAccent)
                                .accessibilityLabel("Download progress \(percentage) percent")
                        } else {
                            Text("Installing…")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(Color.brandAccent)
                        }
                    } else if availableUpdate(for: result) != nil {
                        UpdateBadgeView()
                    }
                }
                Text("\(ApplicationLanguage.localizedString(result.source.title)) · \(result.subtitle)")
                    .font(.caption)
                    .foregroundStyle(Color.textSecondary)
                    .lineLimit(1)
                if let version = result.version, !version.isEmpty {
                    Text("Version \(version)")
                        .font(.caption2)
                        .foregroundStyle(Color.textTertiary)
                }
            }

            Spacer(minLength: 8)

            actionButtons(for: result)
        }
        .padding(.vertical, 8)
        .padding(.horizontal, 6)
        .contentShape(Rectangle())
        .contextMenu {
            if let application = result.installedApplication,
               supportsReviewedUninstall(result) {
                let isSelected = selectedApplicationPaths.contains(application.path)
                Button {
                    if isSelected { selectedApplicationPaths.remove(application.path) }
                    else { selectedApplicationPaths.insert(application.path) }
                } label: {
                    Label(
                        isSelected ? "Remove from Batch Uninstall" : "Select for Batch Uninstall",
                        systemImage: isSelected ? "minus.circle" : "checkmark.circle"
                    )
                }
                .disabled(isPreparingUninstallReview)
                Divider()
            }

            if result.installedApplication != nil,
               let key = collectionKey(for: result) {
                ForEach(collectionStore.collections) { collection in
                    if collection.applicationKeys.contains(key) {
                        Button("Remove from \(collection.name)") {
                            collectionStore.remove(key, from: collection.id)
                            portsManager.appendConsoleLog("[Collections] Removed \(result.name) from \(collection.name).")
                        }
                    } else {
                        Button("Add to \(collection.name)") {
                            collectionStore.add(key, to: collection.id)
                            portsManager.appendConsoleLog("[Collections] Added \(result.name) to \(collection.name).")
                        }
                    }
                }
                if !collectionStore.collections.isEmpty { Divider() }
                Button("New Collection…") {
                    pendingCollectionApplicationKeys = [key]
                    newCollectionName = ""
                    isShowingCollectionPrompt = true
                }
            }
        }
    }

    private func supportsReviewedUninstall(_ result: ApplicationsSourceSearchService.Result) -> Bool {
        guard result.installedApplication != nil else { return false }
        switch result.source {
        case .macPorts, .homeBrew, .appStore:
            return false
        case .all, .local, .repoStore:
            return true
        }
    }

    private func collectionKey(for result: ApplicationsSourceSearchService.Result) -> String? {
        result.installedApplication?.bundleIdentifier
            ?? result.bundleIdentifier
            ?? result.installedApplication?.path
    }

    @ViewBuilder
    private func applicationDetails(for result: ApplicationsSourceSearchService.Result) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                HStack(spacing: 12) {
                    Button {
                        selectedResultID = nil
                    } label: {
                        Label("Back", systemImage: "chevron.left")
                    }
                    .buttonStyle(.themeSecondary)

                    Text(result.name)
                        .font(.title2.bold())
                        .foregroundStyle(Color.textPrimary)
                        .lineLimit(2)

                    Spacer(minLength: 0)
                }

                VStack(alignment: .leading, spacing: 10) {
                    Label(ApplicationLanguage.localizedString(installationStatus(for: result)), systemImage: result.isInstalled ? "checkmark.circle.fill" : "arrow.down.circle")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(availableUpdate(for: result) == nil ? Color.textSecondary : Color.brandAccent)
                    if let path = result.installedApplication?.path,
                       let percentage = portsManager.applicationUpdateProgress[path] {
                        Text("\(percentage)%")
                            .font(.caption.monospacedDigit().weight(.semibold))
                            .foregroundStyle(Color.brandAccent)
                            .accessibilityLabel("Download progress \(percentage) percent")
                    } else if let percentage = portsManager.repositoryApplicationInstallProgress[result.id] {
                        Text(percentage < 100 ? "Downloading \(percentage)%" : "Installing…")
                            .font(.caption.monospacedDigit().weight(.semibold))
                            .foregroundStyle(Color.brandAccent)
                    }
                    actionButtons(for: result, fullWidth: true)
                }

                Divider()

                VStack(alignment: .leading, spacing: 14) {
                    Text("Application Details")
                        .font(.headline)
                        .foregroundStyle(Color.textPrimary)

                    detailLine("Size", value: sizeDescription(for: result))
                    if let developer = developer(for: result) {
                        detailLine("Developer", value: developer)
                    }
                    detailLine("Source", value: result.source.title)

                    if let description = applicationDescription(for: result) {
                        detailLine("Description", value: description)
                    }
                    if let version = result.version, !version.isEmpty {
                        detailLine("Version", value: version)
                    }
                    if let bundleIdentifier = result.bundleIdentifier, !bundleIdentifier.isEmpty {
                        detailLine("Bundle ID", value: bundleIdentifier)
                    }
                    if let application = result.installedApplication {
                        detailLine("Location", value: application.path)
                        updateDetails(for: application)
                        Button {
                            Task {
                                await portsManager.withOperationLog(
                                    "Open application \(application.name) at \(application.path)",
                                    operation: { await SystemWorkspaceService.open(application.url) },
                                    failureMessage: { opened in opened ? nil : "The application could not be opened." }
                                )
                            }
                        } label: {
                            Label("Open Application", systemImage: "arrow.up.right.square")
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.themeSecondary)
                    } else if !result.subtitle.isEmpty,
                              result.subtitle != result.developer,
                              result.subtitle != result.description {
                        detailLine("Source Details", value: result.subtitle)
                    }

                    if !query.isEmpty, let url = result.actionURL,
                       result.source == .homeBrew {
                        Link("Open Project Website", destination: url)
                            .font(.caption)
                    }
                }
            }
            .padding(24)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .background(Color.surfacePrimary)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func detailLine(_ title: String, value: String) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(ApplicationLanguage.localizedString(title))
                .font(.caption.weight(.semibold))
                .foregroundStyle(Color.textSecondary)
            Text(value)
                .font(.caption)
                .foregroundStyle(Color.textPrimary)
                .textSelection(.enabled)
        }
    }

    private func installationStatus(for result: ApplicationsSourceSearchService.Result) -> String {
        guard result.isInstalled else { return "Not installed" }
        if availableUpdate(for: result) != nil { return "Installed · Update available" }
        if portsManager.isCheckingApplicationUpdates || applicationUpdatesNeedRefresh {
            return "Installed · Checking for updates"
        }
        if result.installedApplication == nil && result.source != .macPorts {
            return "Installed"
        }
        return "Installed · Up to date"
    }

    private func sizeDescription(for result: ApplicationsSourceSearchService.Result) -> String {
        guard let application = result.installedApplication else { return "Available after installation" }
        if let size = applicationSizes[application.path] {
            return ByteCountFormatter.string(fromByteCount: size, countStyle: .file)
        }
        return loadingApplicationSizes.contains(application.path) ? "Calculating..." : "Not available"
    }

    private func developer(for result: ApplicationsSourceSearchService.Result) -> String? {
        if let developer = nonEmpty(result.developer) { return developer }
        guard let application = result.installedApplication else { return nil }
        return metadata(for: application).developer
    }

    private func applicationDescription(for result: ApplicationsSourceSearchService.Result) -> String? {
        if let description = nonEmpty(result.description) { return description }
        guard let application = result.installedApplication else { return nil }
        return metadata(for: application).description
    }

    private func metadata(for application: InstalledApplication) -> (developer: String?, description: String?) {
        guard let info = Bundle(url: application.url)?.infoDictionary else { return (nil, nil) }
        let copyright = info["NSHumanReadableCopyright"] as? String
        let developer = copyright.flatMap(developerName(fromCopyright:))
        let description = (info["CFBundleGetInfoString"] as? String)
            .flatMap(nonEmpty)
        return (developer, description)
    }

    private func developerName(fromCopyright copyright: String) -> String? {
        guard let marker = copyright.range(of: "©") else { return nil }
        let name = copyright[marker.upperBound...]
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .replacingOccurrences(of: #"^\d{4}\s*"#, with: "", options: .regularExpression)
        return nonEmpty(name)
    }

    private func nonEmpty(_ value: String?) -> String? {
        guard let value else { return nil }
        let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    private func loadApplicationSize(for application: InstalledApplication) {
        let path = application.path
        guard applicationSizes[path] == nil,
              loadingApplicationSizes.insert(path).inserted else { return }
        Task {
            let size = await portsManager.withOperationLog("Calculate application size for \(application.name)") {
                await uninstaller.size(ofApplicationAt: path)
            }
            applicationSizes[path] = size
            loadingApplicationSizes.remove(path)
        }
    }

    private func updateRemoteInstalledMatches() {
        installedApplicationsGeneration += 1
        let generation = installedApplicationsGeneration
        let results = remoteResults
        let applications = portsManager.installedApplications
        selectedApplicationPaths.formIntersection(Set(applications.map(\.path)))
        let catalog = caskCatalog
        let matchingTaskID = searchTaskID
        Task {
            let updatedResults = await Task.detached(priority: .utility) {
                ApplicationsSourceSearchService.matchingInstalledApplications(
                    in: results,
                    applications: applications,
                    caskCatalog: catalog
                )
            }.value
            let matchesCurrentSearch = generation == installedApplicationsGeneration
                && matchingTaskID == searchTaskID
                && results == remoteResults
            guard !Task.isCancelled, matchesCurrentSearch else { return }
            remoteResults = updatedResults
            await refreshCaskMatches()
        }
    }

    @ViewBuilder
    private func actionButtons(for result: ApplicationsSourceSearchService.Result, fullWidth: Bool = false) -> some View {
        let isActionDisabled = portsManager.state.isLoading
            || portsManager.isUpgradingApplications
            || portsManager.isRefreshingApplications
            || portsManager.isCheckingApplicationUpdates
            || !portsManager.repositoryApplicationsInstalling.isEmpty
            || isPreparingUninstallReview
        let isRepositoryInstallInProgress = portsManager.repositoryApplicationsInstalling.contains(result.id)
        let installProgress = portsManager.repositoryApplicationInstallProgress[result.id] ?? 0
        let updateForApplication = availableUpdate(for: result)
        let shouldOpenSparkleUpdatePage = shouldOpenUpdatePage(for: result, update: updateForApplication)
        let isPreparingThisUninstall = result.installedApplication.map {
            preparingUninstallPaths.contains($0.path)
        } ?? false

        if result.isInstalled {
            HStack(spacing: 8) {
                Button {
                    performAction(for: result)
                } label: {
                    if isPreparingThisUninstall {
                        HStack(spacing: 7) {
                            ProgressView().controlSize(.small)
                            Text("Preparing…")
                        }
                        .frame(maxWidth: fullWidth ? .infinity : nil)
                    } else {
                        actionButtonLabel(title: "Uninstall", symbol: "trash", fullWidth: fullWidth)
                    }
                }
                .buttonStyle(.themeSecondary)
                .disabled(isActionDisabled)

                if updateForApplication != nil {
                    Button {
                        performUpdate(for: result)
                    } label: {
                        actionButtonLabel(
                            title: shouldOpenSparkleUpdatePage ? "Open" : "Upgrade",
                            symbol: shouldOpenSparkleUpdatePage ? "arrow.up.right.square" : "arrow.up.circle",
                            fullWidth: fullWidth
                        )
                    }
                    .buttonStyle(.themeAccent)
                    .disabled(isActionDisabled)
                }
            }
        } else {
            Button {
                performAction(for: result)
            } label: {
                if isRepositoryInstallInProgress {
                    HStack(spacing: 7) {
                        ProgressView()
                            .controlSize(.small)
                        Text(installProgress < 100 ? "Downloading \(installProgress)%" : "Installing…")
                    }
                    .frame(maxWidth: fullWidth ? .infinity : nil)
                } else {
                    actionButtonLabel(title: "Install", symbol: "arrow.down.circle", fullWidth: fullWidth)
                }
            }
            .buttonStyle(.themeAccent)
            .disabled(isActionDisabled || isRepositoryInstallInProgress)
        }
    }

    private func actionButtonLabel(title: String, symbol: String, fullWidth: Bool) -> some View {
        Group {
            if fullWidth {
                Label(ApplicationLanguage.localizedString(title), systemImage: symbol)
                    .frame(maxWidth: .infinity)
            } else {
                Text(ApplicationLanguage.localizedString(title))
            }
        }
    }

    @ViewBuilder
    private func updateDetails(for application: InstalledApplication) -> some View {
        let updateResults = portsManager.applicationUpdates(for: application)
        if !updateResults.isEmpty {
            VStack(alignment: .leading, spacing: 10) {
                Text("Updates")
                    .font(.headline)
                    .foregroundStyle(Color.textPrimary)
                ForEach(updateResults, id: \.source) { update in
                    VStack(alignment: .leading, spacing: 4) {
                        Text(ApplicationLanguage.localizedString(update.source.title))
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(update.isAvailable ? Color.brandAccent : Color.textSecondary)
                        if let percentage = portsManager.applicationUpdateProgress[application.path], update.source == .sparkle {
                            Text("\(percentage)%")
                                .font(.caption.monospacedDigit().weight(.semibold))
                                .foregroundStyle(Color.brandAccent)
                        } else {
                            Text(update.latestVersion.map { "\(update.installedVersion ?? application.bundleVersion ?? "Unknown") → \($0)" } ?? ApplicationLanguage.localizedString(update.message))
                                .font(.caption)
                                .foregroundStyle(Color.textSecondary)
                        }
                    }
                }
            }
        }
    }

    private var emptyTitle: String {
        if selectedFilter == .updates { return "No Updates Available" }
        return query.isEmpty ? "No Installed Applications" : "No Search Results"
    }

    private var emptyDescription: String {
        if selectedFilter == .updates {
            return "No installed applications have updates available."
        }
        if query.isEmpty {
            return "No installed applications match this source filter."
        }
        if !searchMessage.isEmpty {
            return searchMessage
        }
        return "Try another search or choose a different source in Filter."
    }

    private func loadHomebrewCatalog() async {
        portsManager.appendConsoleLog("[操作] 加载 Homebrew Cask 目录：开始")
        do {
            caskCatalog = try await HomebrewCaskCatalog.load()
            portsManager.appendConsoleLog("[操作] 加载 Homebrew Cask 目录：完成，共 \(caskCatalog.count) 项")
        } catch {
            searchMessage = "Homebrew catalog unavailable"
            portsManager.appendConsoleLog("[操作] 加载 Homebrew Cask 目录：失败，\(error.localizedDescription)")
        }
    }

    private func refreshCaskMatches() async {
        let applications = portsManager.installedApplications
        let catalog = caskCatalog
        let matches = await Task.detached(priority: .utility) {
            var matches: [String: HomebrewCaskRelease] = [:]
            for application in applications {
                if let match = HomebrewCaskCatalog.match(for: application, in: catalog) {
                    matches[application.path] = match
                }
            }
            return matches
        }.value
        guard !Task.isCancelled else { return }
        matchedCasksByApplicationPath = matches
    }

    private func checkSoftwareUpdatesWhenReady() async {
        while portsManager.isInitializing
            || portsManager.state.isLoading
            || portsManager.isRefreshingApplications
            || portsManager.isCheckingApplicationUpdates {
            try? await Task.sleep(nanoseconds: 500_000_000)
            guard !Task.isCancelled else { return }
        }
        guard !Task.isCancelled, applicationUpdatesNeedRefresh else { return }
        await portsManager.checkSoftwareUpdates()
    }

    private func refreshApplicationsList() async {
        guard !isRefreshingList else { return }
        isRefreshingList = true
        defer { isRefreshingList = false }

        await portsManager.checkSoftwareUpdates()
        if !query.isEmpty {
            await searchSources()
        }
    }

    private func searchSources() async {
        if selectedFilter == .updates {
            remoteResults = []
            searchMessage = ""
            selectedResultID = nil
            return
        }
        guard !query.isEmpty else {
            remoteResults = []
            searchMessage = ""
            selectedResultID = nil
            return
        }

        let currentQuery = query
        let currentSource = selectedSource
        selectedResultID = nil
        searchMessage = "Searching..."
        do {
            try await Task.sleep(nanoseconds: 300_000_000)
        } catch {
            return
        }
        guard !Task.isCancelled else { return }
        portsManager.appendConsoleLog("[操作] 应用与软件包搜索：开始，关键词“\(currentQuery)”，来源“\(currentSource.title)”")

        async let sourceResponse = ApplicationsSourceSearchService.search(query: currentQuery, source: currentSource)
        async let portResults = searchMacPorts(query: currentQuery, source: currentSource)
        let (response, macPortsResults) = await (sourceResponse, portResults)
        guard !Task.isCancelled, query == currentQuery, selectedSource == currentSource else {
            portsManager.appendConsoleLog("[操作] 应用与软件包搜索：已取消，关键词“\(currentQuery)”，来源“\(currentSource.title)”")
            return
        }

        let applications = portsManager.installedApplications
        let catalog = caskCatalog
        let allResults = await Task.detached(priority: .utility) {
            ApplicationsSourceSearchService.matchingInstalledApplications(
                in: response.results + macPortsResults,
                applications: applications,
                caskCatalog: catalog
            )
        }.value
        guard !Task.isCancelled, query == currentQuery, selectedSource == currentSource else {
            portsManager.appendConsoleLog("[操作] 应用与软件包搜索：已取消，关键词“\(currentQuery)”，来源“\(currentSource.title)”")
            return
        }
        remoteResults = allResults
        let errors = response.errors
        searchMessage = errors.isEmpty
            ? "Search results: \(remoteResults.count)"
            : "Some sources could not be searched: \(errors.joined(separator: "; "))"
        let errorSummary = errors.isEmpty ? "" : "；来源错误：\(errors.joined(separator: "; "))"
        portsManager.appendConsoleLog("[操作] 应用与软件包搜索：完成，结果 \(remoteResults.count) 项\(errorSummary)")
    }

    private func searchMacPorts(
        query: String,
        source: ApplicationsSourceSearchService.Source
    ) async -> [ApplicationsSourceSearchService.Result] {
        guard source == .all || source == .macPorts else { return [] }
        let ports = await portsManager.searchPortsReturningResults(query: query)
        return ports.map { port in
            ApplicationsSourceSearchService.Result(
                id: "macports:\(port.name)",
                source: .macPorts,
                name: port.name,
                subtitle: port.summary,
                version: port.version,
                bundleIdentifier: nil,
                packageIdentifier: port.name,
                actionURL: nil,
                sourceInstalled: port.isInstalled,
                installedApplication: nil,
                description: port.summary
            )
        }
    }

    private func source(for application: InstalledApplication) -> ApplicationsSourceSearchService.Source {
        if application.portName != nil { return .macPorts }
        if application.hasAppStoreReceipt { return .appStore }
        if let cask = matchedCasksByApplicationPath[application.path],
           portsManager.isHomebrewCaskInstalled(cask.token) {
            return .homeBrew
        }
        if application.sparkleFeedURL?.host?.localizedCaseInsensitiveContains("github.com") == true {
            return .repoStore
        }
        return .local
    }

    private func appIcon(for result: ApplicationsSourceSearchService.Result) -> Image {
        if let path = result.installedApplication?.path,
           let icon = applicationIcons[path] {
            return Image(nsImage: icon)
        }
        return Image(systemName: result.source.symbol)
    }

    private func loadApplicationIcon(for result: ApplicationsSourceSearchService.Result) async {
        guard let path = result.installedApplication?.path,
              applicationIcons[path] == nil else { return }
        let icon = await Task.detached(priority: .utility) {
            NSWorkspace.shared.icon(forFile: path)
        }.value
        guard !Task.isCancelled else { return }
        applicationIcons[path] = icon
    }

    private func performAction(for result: ApplicationsSourceSearchService.Result) {
        portsManager.lastError = nil
        if result.isInstalled {
            Task { await uninstall(result) }
        } else {
            install(result)
        }
    }

    private func install(_ result: ApplicationsSourceSearchService.Result) {
        switch result.source {
        case .macPorts:
            guard let name = result.packageIdentifier else { return }
            Task { await portsManager.installPort(Port(name: name, version: result.version ?? "")) }
        case .homeBrew:
            guard let token = result.packageIdentifier else { return }
            Task { await portsManager.installHomebrewCask(token) }
        case .appStore:
            guard let identifier = result.packageIdentifier ?? result.bundleIdentifier else {
                errorMessage = "This App Store result did not provide an application identifier."
                return
            }
            Task {
                await portsManager.performAppStoreCommand(
                    .install(isFree: result.isFreeAppStoreDownload == true),
                    applicationName: result.name,
                    applicationIdentifier: identifier
                )
            }
        case .repoStore:
            guard let repository = result.packageIdentifier else {
                errorMessage = "This repository did not provide an installation identifier."
                return
            }
            Task { await portsManager.installRepositoryApplication(repository) }
        case .all, .local:
            errorMessage = "Choose an application source before installing."
        }
    }

    private func uninstall(_ result: ApplicationsSourceSearchService.Result) async {
        if result.source == .appStore,
           let identifier = result.packageIdentifier ?? result.installedApplication?.bundleIdentifier {
            await portsManager.performAppStoreCommand(
                .uninstall,
                applicationName: result.name,
                applicationIdentifier: identifier
            )
            return
        }
        if result.source == .macPorts,
           result.sourceInstalled,
           let packageIdentifier = result.packageIdentifier {
            await portsManager.uninstallPort(Port(name: packageIdentifier))
            return
        }
        if result.source == .homeBrew,
           result.sourceInstalled,
           let packageIdentifier = result.packageIdentifier {
            await portsManager.uninstallHomebrewCask(packageIdentifier)
            return
        }
        guard let application = result.installedApplication else {
            errorMessage = "The installed application could not be located for uninstall."
            return
        }
        await prepareUninstallReview(for: [application.path])
    }

    private func prepareUninstallReview(for paths: [String]) async {
        let normalizedPaths = Set(paths.map { URL(fileURLWithPath: $0).standardizedFileURL.path })
        guard !normalizedPaths.isEmpty else { return }
        guard !isPreparingUninstallReview else {
            queuedUninstallReviewPaths.formUnion(normalizedPaths)
            preparingUninstallPaths.formUnion(normalizedPaths)
            return
        }
        var requestedPaths = normalizedPaths
        isPreparingUninstallReview = true
        preparingUninstallPaths.formUnion(normalizedPaths)
        defer {
            isPreparingUninstallReview = false
            preparingUninstallPaths.subtract(requestedPaths)
        }

        let discovered = await portsManager.withOperationLog(
            "Find installed applications and Bundle ID leftovers"
        ) {
            await uninstaller.discover()
        }
        requestedPaths.formUnion(queuedUninstallReviewPaths)
        queuedUninstallReviewPaths.removeAll()
        let foundApplications = discovered.filter {
            requestedPaths.contains(URL(fileURLWithPath: $0.path).standardizedFileURL.path)
        }
        let matches = foundApplications.filter { !$0.isSystemApp }
        let matchedPaths = Set(matches.map { URL(fileURLWithPath: $0.path).standardizedFileURL.path })
        let missingCount = requestedPaths.subtracting(matchedPaths).count
        if missingCount > 0 {
            portsManager.appendConsoleLog("[Applications] \(missingCount) uninstall target(s) were missing, protected, or could not be verified in supported user application folders.")
        }
        guard !matches.isEmpty else {
            errorMessage = foundApplications.isEmpty
                ? "The installed application could not be located for uninstall."
                : "System applications cannot be uninstalled."
            return
        }
        reviewApplications = matches
        presentedSheet = .uninstallReview
    }

    private func handleFinderRequest() async {
        guard let pending = finderUninstallCoordinator.request,
              let request = finderUninstallCoordinator.consumeRequest(id: pending.id) else { return }
        await prepareUninstallReview(for: request.applicationPaths)
    }

    private func createCollection() {
        guard let id = collectionStore.create(
            name: newCollectionName,
            applicationKeys: pendingCollectionApplicationKeys
        ) else {
            errorMessage = "Enter a new name for this collection."
            return
        }
        selectedCollectionID = id.uuidString
        portsManager.appendConsoleLog(
            "[Collections] Created collection \(newCollectionName.trimmingCharacters(in: .whitespacesAndNewlines)) with \(pendingCollectionApplicationKeys.count) app(s)."
        )
        pendingCollectionApplicationKeys = []
        newCollectionName = ""
    }

    private func availableUpdate(for result: ApplicationsSourceSearchService.Result) -> ApplicationUpdateResult? {
        if let application = result.installedApplication,
           let update = portsManager.applicationUpdate(for: application) {
            return update
        }
        guard result.source == .macPorts,
              let packageIdentifier = result.packageIdentifier,
              let port = portsManager.outdatedPorts.first(where: { $0.name == packageIdentifier }) else {
            return nil
        }
        return .macPorts(port)
    }

    private func shouldOpenUpdatePage(
        for result: ApplicationsSourceSearchService.Result,
        update: ApplicationUpdateResult?
    ) -> Bool {
        guard let application = result.installedApplication,
              let update,
              update.source == .sparkle else {
            return false
        }
        return !portsManager.canInstallSparkleUpdate(application, update: update)
    }

    private func performUpdate(for result: ApplicationsSourceSearchService.Result) {
        guard let update = availableUpdate(for: result) else { return }
        switch update.source {
        case .macPorts:
            guard let portName = result.installedApplication?.portName ?? result.packageIdentifier,
                  let port = portsManager.outdatedPorts.first(where: { $0.name == portName }) else { return }
            Task { await portsManager.updatePort(port) }
        case .homebrew:
            guard let token = update.caskToken else { return }
            Task { await portsManager.updateHomebrewCask(token) }
        case .sparkle:
            guard let application = result.installedApplication else {
                errorMessage = "The installed application could not be located for update."
                return
            }
            Task { await portsManager.updateSparkleApplication(application, update: update) }
        case .appStore:
            guard let identifier = result.packageIdentifier
                ?? result.installedApplication?.bundleIdentifier
                ?? result.bundleIdentifier else {
                errorMessage = "This App Store application did not provide an update identifier."
                return
            }
            Task {
                await portsManager.performAppStoreCommand(
                    .update,
                    applicationName: result.name,
                    applicationIdentifier: identifier
                )
            }
        }
    }
}
