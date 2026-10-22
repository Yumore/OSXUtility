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
        case all = "All"
        case managed = "MacPorts"
        case updates = "Updates"
    }

    private var filteredApplications: [InstalledApplication] {
        portsManager.installedApplications.filter { application in
            let matchesSearch = searchText.isEmpty
                || application.name.localizedCaseInsensitiveContains(searchText)
                || (application.portName?.localizedCaseInsensitiveContains(searchText) ?? false)
            guard matchesSearch else { return false }

            switch filter {
            case .all: return true
            case .managed: return application.portName != nil
            case .updates: return update(for: application) != nil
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
                            ThemedSearchField(placeholder: "Filter applications...", text: $searchText)

                            Button {
                                Task { await portsManager.refreshInstalledPorts() }
                            } label: {
                                Label("Refresh", systemImage: "arrow.clockwise")
                            }
                            .buttonStyle(.themeSecondary)
                            .disabled(portsManager.state.isLoading || portsManager.isRefreshingApplications)
                        }

                        Picker("Applications", selection: $filter) {
                            ForEach(Filter.allCases, id: \.self) { option in
                                Text(option.rawValue).tag(option)
                            }
                        }
                        .pickerStyle(.segmented)
                    }
                    .panelHeaderStyle()

                    if portsManager.isRefreshingApplications && portsManager.installedApplications.isEmpty {
                        ProgressView("Scanning applications...")
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                            .background(Color.surfacePrimary)
                    } else if filteredApplications.isEmpty {
                        ContentUnavailableView {
                            Label("No Applications", systemImage: "app.dashed")
                        } description: {
                            Text(filter == .updates
                                 ? "No MacPorts-managed applications have updates available."
                                 : "No applications match this filter.")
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
                                             ?? "Not managed by MacPorts")
                                            .font(.caption)
                                            .foregroundStyle(Color.textSecondary)
                                    }

                                    Spacer()

                                    if update(for: application) != nil {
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
                            Button("Update All Apps") {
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

                        if let portName = application.portName {
                            Label("Managed by MacPorts: \(portName)", systemImage: "shippingbox.fill")
                                .foregroundStyle(Color.brandPrimary)
                        } else {
                            Text("This application is not registered to a MacPorts port, so MacPorts cannot update it.")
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

                        if let port = update(for: application) {
                            Text("Port \(port.installedVersion ?? "") → \(port.version)")
                                .font(.subheadline)
                                .foregroundStyle(Color.brandAccent)
                        } else if application.portName != nil {
                            Text("No MacPorts update is available for this application.")
                                .font(.subheadline)
                                .foregroundStyle(Color.textSecondary)
                        }

                        VStack(spacing: 12) {
                            if let port = update(for: application) {
                                Button {
                                    Task { await portsManager.updatePort(port) }
                                } label: {
                                    Label("Update via MacPorts", systemImage: "arrow.triangle.2.circlepath")
                                        .frame(maxWidth: .infinity)
                                }
                                .buttonStyle(.themeAccent)
                                .disabled(portsManager.state.isLoading)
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
            EmptySelectionView(icon: "app", message: "Select an application to view its MacPorts update status")
        }
    }

    private func update(for application: InstalledApplication) -> Port? {
        guard let portName = application.portName else { return nil }
        return portsManager.outdatedPorts.first { $0.name == portName }
    }
}
