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
    @State private var isRefreshingList = false
    @State private var applicationSizes: [String: Int64] = [:]
    @State private var loadingApplicationSizes: Set<String> = []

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

    private var applicationUpdatesNeedRefresh: Bool {
        guard let checkedAt = portsManager.applicationUpdatesCheckedAt else { return true }
        return Date().timeIntervalSince(checkedAt) >= 15 * 60
    }

    var body: some View {
        applicationBrowser
            .background(Color.surfacePrimary)
            .navigationTitle("Applications")
            .task {
                await loadHomebrewCatalog()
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
                remoteResults = remoteResults.map { result in
                    result.matching(installedApplication(for: result))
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
                Text(errorMessage)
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

                Picker("Filter", selection: $selectedSource) {
                    ForEach(sourceFilters) { source in
                        Text(source.title).tag(source)
                    }
                }
                .pickerStyle(.menu)
                .fixedSize()

                Button {
                    Task { await refreshApplicationsList() }
                } label: {
                    if isRefreshingList
                        || portsManager.isCheckingApplicationUpdates
                        || portsManager.isAutomaticallyUpdatingApplications
                        || portsManager.state.isLoading {
                        ProgressView()
                            .controlSize(.small)
                            .frame(width: 18, height: 18)
                    } else {
                        Image(systemName: "arrow.clockwise")
                    }
                }
                .buttonStyle(.themeSecondary)
                .help("Refresh applications and check for updates")
                .disabled(isRefreshingList || portsManager.isCheckingApplicationUpdates || portsManager.isAutomaticallyUpdatingApplications || portsManager.state.isLoading || portsManager.isRefreshingApplications)

                Text(statusText)
                    .font(.caption)
                    .foregroundStyle(Color.textSecondary)
                    .lineLimit(1)
                    .fixedSize(horizontal: true, vertical: false)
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
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.surfacePrimary)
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
                    } else if availableUpdate(for: result) != nil {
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

            actionButtons(for: result)
        }
        .padding(.vertical, 8)
        .padding(.horizontal, 6)
        .contentShape(Rectangle())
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
                    Label(installationStatus(for: result), systemImage: result.isInstalled ? "checkmark.circle.fill" : "arrow.down.circle")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(availableUpdate(for: result) == nil ? Color.textSecondary : Color.brandAccent)
                    if let path = result.installedApplication?.path,
                       let percentage = portsManager.applicationUpdateProgress[path] {
                        Text("\(percentage)%")
                            .font(.caption.monospacedDigit().weight(.semibold))
                            .foregroundStyle(Color.brandAccent)
                            .accessibilityLabel("Download progress \(percentage) percent")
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
                            NSWorkspace.shared.open(application.url)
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
            Text(title)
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
            let size = await uninstaller.size(ofApplicationAt: path)
            applicationSizes[path] = size
            loadingApplicationSizes.remove(path)
        }
    }

    @ViewBuilder
    private func actionButtons(for result: ApplicationsSourceSearchService.Result, fullWidth: Bool = false) -> some View {
        let isActionDisabled = portsManager.state.isLoading
            || portsManager.isAutomaticallyUpdatingApplications
            || portsManager.isRefreshingApplications
            || portsManager.isCheckingApplicationUpdates

        if result.isInstalled {
            HStack(spacing: 8) {
                Button {
                    performAction(for: result)
                } label: {
                    actionButtonLabel(title: "Uninstall", symbol: "trash", fullWidth: fullWidth)
                }
                .buttonStyle(.themeSecondary)
                .disabled(isActionDisabled)

                if availableUpdate(for: result) != nil {
                    Button {
                        performUpdate(for: result)
                    } label: {
                        actionButtonLabel(title: "Upgrade", symbol: "arrow.up.circle", fullWidth: fullWidth)
                    }
                    .buttonStyle(.themeAccent)
                    .disabled(isActionDisabled)
                }
            }
        } else {
            Button {
                performAction(for: result)
            } label: {
                actionButtonLabel(title: "Install", symbol: "arrow.down.circle", fullWidth: fullWidth)
            }
            .buttonStyle(.themeAccent)
            .disabled(isActionDisabled)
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
                        if let percentage = portsManager.applicationUpdateProgress[application.path], update.source == .sparkle {
                            Text("\(percentage)%")
                                .font(.caption.monospacedDigit().weight(.semibold))
                                .foregroundStyle(Color.brandAccent)
                        } else {
                            Text(update.latestVersion.map { "\(update.installedVersion ?? application.bundleVersion ?? "Unknown") → \($0)" } ?? update.message)
                                .font(.caption)
                                .foregroundStyle(Color.textSecondary)
                        }
                    }
                }
            }
        }
    }

    private var statusText: String {
        let resultCount = query.isEmpty
            ? "Installed apps: \(visibleResults.count)"
            : (searchMessage.isEmpty ? "Search results: \(visibleResults.count)" : searchMessage)
        return isRefreshingList || portsManager.isCheckingApplicationUpdates
            ? "\(resultCount) · Refreshing applications and updates..."
            : resultCount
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

    private func checkSoftwareUpdatesWhenReady() async {
        while portsManager.state.isLoading || portsManager.isRefreshingApplications || portsManager.isCheckingApplicationUpdates {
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
                installedApplication: nil,
                description: port.summary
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
            if let url = update.updateURL { NSWorkspace.shared.open(url) }
        case .appStore:
            NSWorkspace.shared.open(update.updateURL ?? URL(string: "macappstore://showUpdatesPage")!)
        }
    }
}
