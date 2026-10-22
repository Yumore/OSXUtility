import SwiftUI

struct ApplicationsView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @State private var searchText = ""
    @State private var selectedPath: String?
    @State private var filter: Filter = .all
    @State private var selectedSection: Section = .installed

    private enum Section: String, CaseIterable {
        case installed = "Installed Apps"
        case uninstaller = "App Uninstaller"
    }

    private enum Filter: String, CaseIterable {
        case all
        case updates
        case macPorts
        case homebrew
        case sparkle
        case appStore

        var title: String {
            switch self {
            case .all: return "All"
            case .updates: return "Updates"
            case .macPorts: return "MacPorts"
            case .homebrew: return "Homebrew"
            case .sparkle: return "Sparkle"
            case .appStore: return "App Store"
            }
        }
    }

    private var filteredApplications: [InstalledApplication] {
        portsManager.installedApplications.filter { application in
            let matchesSearch = searchText.isEmpty
                || application.name.localizedCaseInsensitiveContains(searchText)
                || (application.bundleIdentifier?.localizedCaseInsensitiveContains(searchText) ?? false)
                || (application.portName?.localizedCaseInsensitiveContains(searchText) ?? false)
                || application.path.localizedCaseInsensitiveContains(searchText)
            guard matchesSearch else { return false }

            switch filter {
            case .all: return true
            case .updates: return update(for: application)?.isAvailable == true
            case .macPorts: return application.portName != nil
            case .homebrew: return update(for: application)?.source == .homebrew
            case .sparkle: return application.sparkleFeedURL != nil || update(for: application)?.source == .sparkle
            case .appStore: return application.hasAppStoreReceipt || update(for: application)?.source == .appStore
            }
        }
    }

    private var selectedApplication: InstalledApplication? {
        portsManager.installedApplications.first { $0.path == selectedPath }
    }

    private var updatablePorts: [Port] {
        let managedNames = Set(portsManager.installedApplications.compactMap(\.portName))
        return portsManager.outdatedPorts.filter { managedNames.contains($0.name) }
    }

    var body: some View {
        VStack(spacing: 0) {
            Picker("Applications", selection: $selectedSection) {
                ForEach(Section.allCases, id: \.self) { section in
                    Text(section.rawValue).tag(section)
                }
            }
            .pickerStyle(.segmented)
            .frame(maxWidth: 420)
            .padding(.horizontal, 24)
            .padding(.vertical, 14)

            Group {
                switch selectedSection {
                case .installed:
                    applicationBrowser
                case .uninstaller:
                    BeagleXUninstallerView()
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(Color.surfacePrimary)
        .navigationTitle("Applications")
    }

    private var applicationBrowser: some View {
        GeometryReader { geometry in
            HSplitView {
                VStack(spacing: 0) {
                    VStack(spacing: 12) {
                        HStack(spacing: 12) {
                            ThemedSearchField(placeholder: "Search name, Bundle ID, or path...", text: $searchText)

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
                            .help("Check MacPorts, Sparkle, Homebrew Cask, and App Store versions")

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

                        Picker("Filter", selection: $filter) {
                            ForEach(Filter.allCases, id: \.self) { option in
                                Text(option.title).tag(option)
                            }
                        }
                        .pickerStyle(.menu)

                        HStack {
                            Text(updateCheckSummary)
                                .font(.caption)
                                .foregroundStyle(Color.textSecondary)
                            Spacer()
                        }
                    }
                    .panelHeaderStyle()

                    if portsManager.isRefreshingApplications && portsManager.installedApplications.isEmpty {
                        ProgressView("Scanning applications...")
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                            .background(Color.surfacePrimary)
                    } else if filteredApplications.isEmpty {
                        ContentUnavailableView {
                            Label(filter == .updates ? "No Updates Found" : "No Applications", systemImage: "app.dashed")
                        } description: {
                            Text(emptyDescription)
                        }
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .background(Color.surfacePrimary)
                    } else {
                        List(selection: $selectedPath) {
                            ForEach(filteredApplications) { application in
                                HStack(spacing: 12) {
                                    Image(nsImage: NSWorkspace.shared.icon(forFile: application.path))
                                        .resizable()
                                        .frame(width: 36, height: 36)

                                    VStack(alignment: .leading, spacing: 4) {
                                        Text(application.name)
                                            .font(.headline)
                                            .foregroundStyle(Color.textPrimary)
                                            .lineLimit(1)
                                        Text(application.portName.map { "MacPorts: \($0)" }
                                             ?? application.bundleIdentifier
                                                ?? (application.hasAppStoreReceipt ? "App Store receipt found" : "No update source identified"))
                                            .font(.caption)
                                            .foregroundStyle(Color.textSecondary)
                                        if let result = update(for: application) {
                                            Text(result.isAvailable
                                                 ? "\(result.source.title): \(result.installedVersion ?? "?") → \(result.latestVersion ?? "?")"
                                                 : "\(result.source.title): \(result.message)")
                                                .font(.caption2)
                                                .foregroundStyle(result.isAvailable ? Color.brandAccent : Color.textTertiary)
                                                .lineLimit(1)
                                        }
                                    }

                                    Spacer()

                                    if update(for: application)?.isAvailable == true {
                                        UpdateBadgeView()
                                    }
                                }
                                .padding(.vertical, 10)
                                .padding(.horizontal, 8)
                                .tag(application.path)
                            }
                        }
                        .listStyle(.inset(alternatesRowBackgrounds: true))
                        .scrollContentBackground(.hidden)
                        .background(Color.surfacePrimary)
                    }

                    if !updatablePorts.isEmpty {
                        HStack {
                            Text("\(updatablePorts.count) MacPorts port(s) with app updates")
                                .font(.caption)
                                .foregroundStyle(Color.textSecondary)
                            Spacer()
                            Button("Update MacPorts Apps") {
                                Task { await portsManager.updatePorts(updatablePorts) }
                            }
                            .buttonStyle(.themeAccent)
                            .disabled(portsManager.state.isLoading)
                        }
                        .padding(16)
                        .background(LinearGradient.toolbarGradient)
                    }
                }
                .frame(
                    minWidth: 350,
                    idealWidth: max(350, geometry.size.width * 0.45),
                    maxWidth: .infinity,
                    maxHeight: .infinity
                )
                .background(Color.surfacePrimary)

                applicationDetails
                    .frame(minWidth: 300, maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .task {
            if portsManager.installedApplications.isEmpty {
                await portsManager.refreshApplications()
            }
        }
    }

    @ViewBuilder
    private var applicationDetails: some View {
        if let application = selectedApplication {
            ScrollView {
                VStack(alignment: .leading, spacing: 24) {
                    HStack(spacing: 16) {
                        Image(nsImage: NSWorkspace.shared.icon(forFile: application.path))
                            .resizable()
                            .frame(width: 72, height: 72)
                        VStack(alignment: .leading, spacing: 6) {
                            Text(application.name)
                                .font(.title2.bold())
                                .foregroundStyle(Color.textPrimary)
                            if let version = application.bundleVersion {
                                Text("App version \(version)")
                                    .foregroundStyle(Color.textSecondary)
                            }
                        }
                    }

                    VStack(alignment: .leading, spacing: 10) {
                        Text("Application Information")
                            .font(.headline)
                            .foregroundStyle(Color.textPrimary)

                        Text(application.path)
                            .font(.caption.monospaced())
                            .foregroundStyle(Color.textSecondary)
                            .textSelection(.enabled)

                        if let bundleIdentifier = application.bundleIdentifier {
                            Label(bundleIdentifier, systemImage: "number")
                                .font(.caption)
                                .foregroundStyle(Color.textSecondary)
                                .textSelection(.enabled)
                        }

                        if let portName = application.portName {
                            Label("Managed by MacPorts: \(portName)", systemImage: "shippingbox.fill")
                                .foregroundStyle(Color.brandPrimary)
                        } else {
                            Text("This application is not managed by MacPorts.")
                                .foregroundStyle(Color.textSecondary)
                        }
                    }

                    Rectangle()
                        .fill(Color.surfaceSecondary)
                        .frame(height: 1)

                    VStack(alignment: .leading, spacing: 12) {
                        Text("Actions")
                            .font(.headline)
                            .foregroundStyle(Color.textPrimary)

                        if let result = update(for: application) {
                            Label(result.source.title, systemImage: result.source.symbol)
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(result.isAvailable ? Color.brandAccent : Color.textSecondary)
                            if let latestVersion = result.latestVersion {
                                Text("\(result.installedVersion ?? application.bundleVersion ?? "Unknown") → \(latestVersion)")
                                    .font(.subheadline)
                                    .foregroundStyle(result.isAvailable ? Color.brandAccent : Color.textSecondary)
                            }
                            Text(result.message)
                                .font(.caption)
                                .foregroundStyle(Color.textSecondary)
                        } else if portsManager.applicationUpdatesCheckedAt == nil {
                            Text("Check update sources to compare this application with its latest version.")
                                .font(.subheadline)
                                .foregroundStyle(Color.textSecondary)
                        } else {
                            Text("No supported update source returned a version for this application.")
                                .font(.subheadline)
                                .foregroundStyle(Color.textSecondary)
                        }

                        VStack(spacing: 12) {
                            if let result = update(for: application), result.isAvailable {
                                Button {
                                    performUpdate(application, result: result)
                                } label: {
                                    Label(updateActionTitle(for: result), systemImage: "arrow.triangle.2.circlepath")
                                        .frame(maxWidth: .infinity)
                                }
                                .buttonStyle(.themeAccent)
                                .disabled(
                                    portsManager.state.isLoading
                                        || portsManager.isCheckingApplicationUpdates
                                        || portsManager.isRefreshingApplications
                                        || (result.source == .sparkle && result.updateURL == nil)
                                )
                            }

                            Button {
                                NSWorkspace.shared.open(application.url)
                            } label: {
                                Label("Open Application", systemImage: "arrow.up.right.square")
                                    .frame(maxWidth: .infinity)
                            }
                            .buttonStyle(.themeSecondary)
                        }
                    }
                }
                .padding(24)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .background(Color.surfacePrimary)
        } else {
            EmptySelectionView(icon: "app", message: "Select an application to view its update status")
        }
    }

    private var updateCheckSummary: String {
        guard let checkedAt = portsManager.applicationUpdatesCheckedAt else {
            return portsManager.isCheckingApplicationUpdates
                ? "Checking available update sources..."
                : "Search installed apps by name or Bundle ID, then check supported update sources."
        }
        let time = checkedAt.formatted(date: .omitted, time: .shortened)
        return "Last checked at \(time) · \(portsManager.outdatedApplicationsCount) update(s) found"
    }

    private var emptyDescription: String {
        if filter == .updates {
            return portsManager.applicationUpdatesCheckedAt == nil
                ? "Check for updates to compare installed applications with their update sources."
                : "No updates were found in the sources checked for this application list."
        }
        return "No applications match this filter."
    }

    private func update(for application: InstalledApplication) -> ApplicationUpdateResult? {
        portsManager.applicationUpdate(for: application)
    }

    private func updateActionTitle(for result: ApplicationUpdateResult) -> String {
        switch result.source {
        case .macPorts: return "Update via MacPorts"
        case .homebrew: return "Update via Homebrew"
        case .sparkle: return "Open Sparkle Update"
        case .appStore: return "Open App Store Updates"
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
            let url = result.updateURL ?? URL(string: "macappstore://showUpdatesPage")!
            NSWorkspace.shared.open(url)
        }
    }
}
