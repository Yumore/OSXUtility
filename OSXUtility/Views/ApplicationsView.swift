import SwiftUI

struct ApplicationsView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @State private var searchText = ""
    @State private var selectedSource: ApplicationsSourceSearchService.Source = .all
    @State private var selectedResultID: String?
    @State private var remoteResults: [ApplicationsSourceSearchService.Result] = []
    @State private var caskCatalog: [HomebrewCaskRelease] = []
    @State private var searchMessage = ""
    @State private var errorMessage = ""

    private let uninstaller = BeagleXApplicationService()

    private var query: String {
        searchText.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private var sourceFilters: [ApplicationsSourceSearchService.Source] {
        [.all, .macPorts, .homeBrew, .appStore, .repoStore]
    }

    private var localResults: [ApplicationsSourceSearchService.Result] {
        portsManager.installedApplications.compactMap { application in
            let source = source(for: application)
            guard selectedSource == .all || selectedSource == source else { return nil }
            let cask = HomebrewCaskCatalog.match(for: application, in: caskCatalog)
            let isManagedByHomebrew = cask.map { HomebrewCaskCatalog.isInstalled($0.token) } ?? false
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
        query.isEmpty ? localResults : remoteResults
    }

    private var selectedResult: ApplicationsSourceSearchService.Result? {
        visibleResults.first { $0.id == selectedResultID }
    }

    private var searchTaskID: String {
        "\(selectedSource.rawValue)|\(query)"
    }

    var body: some View {
        applicationBrowser
            .background(Color.surfacePrimary)
            .navigationTitle("Applications")
            .task {
                if portsManager.installedApplications.isEmpty {
                    await portsManager.refreshApplications()
                }
                await loadHomebrewCatalog()
            }
            .task(id: searchTaskID) {
                await searchSources()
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
                Text(errorMessage)
            }
    }

    private var errorAlertPresented: Binding<Bool> {
        Binding(
            get: { !errorMessage.isEmpty },
            set: { if !$0 { errorMessage = "" } }
        )
    }

    private var applicationBrowser: some View {
        GeometryReader { geometry in
            HSplitView {
                VStack(spacing: 0) {
                    VStack(spacing: 12) {
                        HStack(spacing: 12) {
                            ThemedSearchField(placeholder: "Search applications and packages...", text: $searchText)

                            Button {
                                Task { await portsManager.checkSoftwareUpdates() }
                            } label: {
                                if portsManager.isCheckingApplicationUpdates {
                                    ProgressView()
                                        .controlSize(.small)
                                        .frame(width: 18, height: 18)
                                } else {
                                    Label("Check Updates", systemImage: "arrow.clockwise.circle")
                                }
                            }
                            .buttonStyle(.themeAccent)
                            .disabled(portsManager.isCheckingApplicationUpdates || portsManager.state.isLoading)
                            .help("Check installed applications against supported update sources")

                            Button {
                                Task {
                                    if portsManager.isMacPortsInstalled {
                                        await portsManager.refreshInstalledPorts()
                                    } else {
                                        await portsManager.refreshApplications()
                                    }
                                }
                            } label: {
                                Image(systemName: "arrow.clockwise")
                            }
                            .buttonStyle(.themeSecondary)
                            .help("Rescan installed applications")
                            .disabled(portsManager.state.isLoading || portsManager.isRefreshingApplications)
                        }

                        HStack {
                            Picker("Filter", selection: $selectedSource) {
                                ForEach(sourceFilters) { source in
                                    Text(source.title).tag(source)
                                }
                            }
                            .pickerStyle(.menu)

                            Spacer()
                            Text(statusText)
                                .font(.caption)
                                .foregroundStyle(Color.textSecondary)
                        }
                    }
                    .panelHeaderStyle()

                    if portsManager.isRefreshingApplications && portsManager.installedApplications.isEmpty && query.isEmpty {
                        ProgressView("Scanning applications...")
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                            .background(Color.surfacePrimary)
                    } else if !query.isEmpty && searchMessage == "Searching..." {
                        ProgressView("Searching selected sources...")
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                            .background(Color.surfacePrimary)
                    } else if visibleResults.isEmpty {
                        ContentUnavailableView {
                            Label(emptyTitle, systemImage: "app.dashed")
                        } description: {
                            Text(emptyDescription)
                        }
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .background(Color.surfacePrimary)
                    } else {
                        List(selection: $selectedResultID) {
                            ForEach(visibleResults) { result in
                                applicationRow(result)
                                    .tag(result.id)
                            }
                        }
                        .listStyle(.inset(alternatesRowBackgrounds: true))
                        .scrollContentBackground(.hidden)
                        .background(Color.surfacePrimary)
                    }
                }
                .frame(
                    minWidth: 440,
                    idealWidth: max(440, geometry.size.width * 0.58),
                    maxWidth: .infinity,
                    maxHeight: .infinity
                )
                .background(Color.surfacePrimary)

                applicationDetails
                    .frame(minWidth: 280, maxWidth: .infinity, maxHeight: .infinity)
            }
        }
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
                    if let application = result.installedApplication,
                       portsManager.applicationUpdates(for: application).contains(where: \.isAvailable) {
                        UpdateBadgeView()
                    }
                }
                Text("\(result.source.title) · \(result.subtitle)")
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

            actionButton(for: result)
        }
        .padding(.vertical, 8)
        .padding(.horizontal, 6)
        .contentShape(Rectangle())
    }

    @ViewBuilder
    private var applicationDetails: some View {
        if let result = selectedResult {
            ScrollView {
                VStack(alignment: .leading, spacing: 22) {
                    HStack(spacing: 14) {
                        appIcon(for: result)
                            .resizable()
                            .frame(width: 64, height: 64)
                        VStack(alignment: .leading, spacing: 5) {
                            Text(result.name)
                                .font(.title2.bold())
                                .foregroundStyle(Color.textPrimary)
                            Label(result.source.title, systemImage: result.source.symbol)
                                .font(.subheadline)
                                .foregroundStyle(Color.textSecondary)
                        }
                    }

                    if let version = result.version, !version.isEmpty {
                        detailLine("Version", value: version)
                    }
                    if let bundleIdentifier = result.bundleIdentifier, !bundleIdentifier.isEmpty {
                        detailLine("Bundle ID", value: bundleIdentifier)
                    }
                    if let application = result.installedApplication {
                        detailLine("Location", value: application.path)
                    } else {
                        detailLine("Source", value: result.subtitle)
                    }

                    if let application = result.installedApplication {
                        updateDetails(for: application)
                        Button {
                            NSWorkspace.shared.open(application.url)
                        } label: {
                            Label("Open Application", systemImage: "arrow.up.right.square")
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.themeSecondary)
                    }

                    actionButton(for: result, fullWidth: true)

                    if !query.isEmpty, let url = result.actionURL,
                       result.source == .homeBrew {
                        Link("Open Project Website", destination: url)
                            .font(.caption)
                    }
                }
                .padding(24)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .background(Color.surfacePrimary)
        } else {
            EmptySelectionView(icon: "app", message: "Select an application to view details and available actions")
        }
    }

    private func detailLine(_ title: String, value: String) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(title)
                .font(.caption.weight(.semibold))
                .foregroundStyle(Color.textSecondary)
            Text(value)
                .font(.caption)
                .foregroundStyle(Color.textPrimary)
                .textSelection(.enabled)
        }
    }

    @ViewBuilder
    private func actionButton(for result: ApplicationsSourceSearchService.Result, fullWidth: Bool = false) -> some View {
        if result.isInstalled {
            Button {
                performAction(for: result)
            } label: {
                actionButtonLabel(title: "Uninstall", symbol: "trash", fullWidth: fullWidth)
            }
            .buttonStyle(.themeSecondary)
            .disabled(portsManager.state.isLoading || portsManager.isRefreshingApplications)
        } else {
            Button {
                performAction(for: result)
            } label: {
                actionButtonLabel(title: "Install", symbol: "arrow.down.circle", fullWidth: fullWidth)
            }
            .buttonStyle(.themeAccent)
            .disabled(portsManager.state.isLoading || portsManager.isRefreshingApplications)
        }
    }

    private func actionButtonLabel(title: String, symbol: String, fullWidth: Bool) -> some View {
        Group {
            if fullWidth {
                Label(title, systemImage: symbol)
                    .frame(maxWidth: .infinity)
            } else {
                Text(title)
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
                        Text(update.source.title)
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(update.isAvailable ? Color.brandAccent : Color.textSecondary)
                        Text(update.latestVersion.map { "\(update.installedVersion ?? application.bundleVersion ?? "Unknown") → \($0)" } ?? update.message)
                            .font(.caption)
                            .foregroundStyle(Color.textSecondary)
                    }
                }
                if let update = portsManager.applicationUpdate(for: application), update.isAvailable {
                    Button(updateActionTitle(for: update)) {
                        performUpdate(application, result: update)
                    }
                    .buttonStyle(.themeAccent)
                    .disabled(portsManager.state.isLoading || portsManager.isCheckingApplicationUpdates)
                }
            }
        }
    }

    private var statusText: String {
        if !query.isEmpty {
            return searchMessage.isEmpty ? "Search results: \(visibleResults.count)" : searchMessage
        }
        return "Installed apps: \(visibleResults.count)"
    }

    private var emptyTitle: String {
        query.isEmpty ? "No Installed Applications" : "No Search Results"
    }

    private var emptyDescription: String {
        if query.isEmpty {
            return "No installed applications match this source filter."
        }
        if !searchMessage.isEmpty {
            return searchMessage
        }
        return "Try another search or choose a different source in Filter."
    }

    private func loadHomebrewCatalog() async {
        do {
            caskCatalog = try await HomebrewCaskCatalog.load()
        } catch {
            searchMessage = "Homebrew catalog unavailable"
        }
    }

    private func searchSources() async {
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

        async let sourceResponse = ApplicationsSourceSearchService.search(query: currentQuery, source: currentSource)
        async let portResults = searchMacPorts(query: currentQuery, source: currentSource)
        let (response, macPortsResults) = await (sourceResponse, portResults)
        guard !Task.isCancelled, query == currentQuery, selectedSource == currentSource else { return }

        var allResults = response.results + macPortsResults
        allResults = allResults.map { result in
            result.matching(installedApplication(for: result))
        }
        remoteResults = allResults.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
        let errors = response.errors
        searchMessage = errors.isEmpty
            ? "Search results: \(remoteResults.count)"
            : "Some sources could not be searched: \(errors.joined(separator: "; "))"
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
                installedApplication: nil
            )
        }
    }

    private func source(for application: InstalledApplication) -> ApplicationsSourceSearchService.Source {
        if application.portName != nil { return .macPorts }
        if application.hasAppStoreReceipt { return .appStore }
        if let cask = HomebrewCaskCatalog.match(for: application, in: caskCatalog),
           HomebrewCaskCatalog.isInstalled(cask.token) {
            return .homeBrew
        }
        if application.sparkleFeedURL?.host?.localizedCaseInsensitiveContains("github.com") == true {
            return .repoStore
        }
        return .local
    }

    private func installedApplication(for result: ApplicationsSourceSearchService.Result) -> InstalledApplication? {
        switch result.source {
        case .macPorts:
            return portsManager.installedApplications.first { $0.portName == result.packageIdentifier }
        case .homeBrew:
            if let identifier = result.bundleIdentifier?.lowercased(), !identifier.isEmpty,
               let match = portsManager.installedApplications.first(where: { $0.bundleIdentifier?.lowercased() == identifier }) {
                return match
            }
            guard let cask = caskCatalog.first(where: { $0.token == result.packageIdentifier }) else { return nil }
            return portsManager.installedApplications.first { application in
                cask.appFilenames.contains(application.fileName)
                    || application.bundleIdentifier.map { cask.bundleIdentifiers.contains($0.lowercased()) } == true
            }
        case .appStore:
            guard let identifier = result.bundleIdentifier?.lowercased(), !identifier.isEmpty else { return nil }
            return portsManager.installedApplications.first { $0.bundleIdentifier?.lowercased() == identifier }
        case .repoStore:
            let repoName = result.name.split(separator: "/").last.map(String.init) ?? result.name
            return portsManager.installedApplications.first { application in
                normalizedName(application.name) == normalizedName(repoName)
            }
        case .all, .local:
            return nil
        }
    }

    private func normalizedName(_ name: String) -> String {
        String(name.lowercased().filter { $0.isLetter || $0.isNumber })
    }

    private func appIcon(for result: ApplicationsSourceSearchService.Result) -> Image {
        if let application = result.installedApplication {
            return Image(nsImage: NSWorkspace.shared.icon(forFile: application.path))
        }
        return Image(systemName: result.source.symbol)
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
        case .appStore, .repoStore:
            if let url = result.actionURL {
                NSWorkspace.shared.open(url)
            } else {
                errorMessage = "This source did not provide an installation page."
            }
        case .all, .local:
            errorMessage = "Choose an application source before installing."
        }
    }

    private func uninstall(_ result: ApplicationsSourceSearchService.Result) async {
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

        let managedApp = BeagleXManagedApp(
            bundleIdentifier: application.bundleIdentifier ?? application.path,
            name: application.name,
            version: application.bundleVersion ?? "—",
            path: application.path,
            sizeBytes: 0,
            leftoverPaths: []
        )
        do {
            try await uninstaller.uninstall(managedApp, includeLeftovers: false, using: portsManager)
            await portsManager.refreshApplications()
            selectedResultID = nil
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func updateActionTitle(for result: ApplicationUpdateResult) -> String {
        switch result.source {
        case .macPorts: "Update via MacPorts"
        case .homebrew: "Update via Homebrew"
        case .sparkle: "Open Sparkle Update"
        case .appStore: "Open App Store Updates"
        }
    }

    private func performUpdate(_ application: InstalledApplication, result: ApplicationUpdateResult) {
        switch result.source {
        case .macPorts:
            guard let portName = application.portName,
                  let port = portsManager.outdatedPorts.first(where: { $0.name == portName }) else { return }
            Task { await portsManager.updatePort(port) }
        case .homebrew:
            guard let token = result.caskToken else { return }
            Task { await portsManager.updateHomebrewCask(token) }
        case .sparkle:
            if let url = result.updateURL { NSWorkspace.shared.open(url) }
        case .appStore:
            NSWorkspace.shared.open(result.updateURL ?? URL(string: "macappstore://showUpdatesPage")!)
        }
    }
}
