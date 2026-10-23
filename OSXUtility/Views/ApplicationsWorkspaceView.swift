import SwiftUI

struct ApplicationsWorkspaceView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @State private var selectedSection: ApplicationsWorkspaceSection = .appLibrary

    var body: some View {
        VStack(spacing: 0) {
            Picker("Applications tools", selection: $selectedSection) {
                ForEach(ApplicationsWorkspaceSection.allCases) { section in
                    Text(section.title(portsManager: portsManager)).tag(section)
                        .help(section.helpText)
                }
            }
            .pickerStyle(.segmented)
            .controlSize(.small)
            .padding(.horizontal, 16)
            .padding(.vertical, 12)

            Divider()

            Group {
                switch selectedSection {
                case .appLibrary:
                    ApplicationsView()
                case .appUpdates:
                    ApplicationsView(showingUpdatesOnly: true)
                case .appUninstaller:
                    BeagleXUninstallerView()
                        .navigationTitle("App Uninstaller")
                case .portSearch:
                    SearchView()
                case .installedPorts:
                    InstalledView()
                case .portUpdates:
                    UpdatesView()
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(Color.surfacePrimary)
    }
}

private enum ApplicationsWorkspaceSection: String, CaseIterable, Identifiable {
    case appLibrary
    case appUpdates
    case appUninstaller
    case portSearch
    case installedPorts
    case portUpdates

    var id: Self { self }

    @MainActor
    func title(portsManager: PortsManager) -> String {
        switch self {
        case .appLibrary: return "App Library"
        case .appUpdates: return "App Updates"
        case .appUninstaller: return "Uninstall"
        case .portSearch: return "Port Search"
        case .installedPorts: return "Ports (\(portsManager.installedPorts.count))"
        case .portUpdates:
            let updateCount = portsManager.outdatedPorts.count
            return updateCount == 0 ? "Port Updates" : "Port Updates (\(updateCount))"
        }
    }

    var helpText: String {
        switch self {
        case .appLibrary: return "Browse installed applications"
        case .appUpdates: return "Review application updates from all detected sources"
        case .appUninstaller: return "Review and uninstall applications"
        case .portSearch: return "Search MacPorts packages"
        case .installedPorts: return "Browse installed MacPorts ports"
        case .portUpdates: return "Review updates for installed MacPorts ports"
        }
    }
}
