import SwiftUI

struct BeagleXUninstallerView: View {
    @EnvironmentObject private var finderUninstallCoordinator: FinderUninstallCoordinator
    @StateObject private var collectionStore = ApplicationCollectionStore()
    @State private var selectedSection: Section = .applications

    private enum Section: String, CaseIterable, Identifiable {
        case applications = "Applications"
        case homebrew = "Homebrew"
        case leftovers = "Leftover Scanner"
        case history = "Recently Uninstalled"

        var id: String { rawValue }
    }

    var body: some View {
        VStack(spacing: 0) {
            Picker("Uninstall", selection: $selectedSection) {
                ForEach(Section.allCases) { section in
                    Text(ApplicationLanguage.localizedString(section.rawValue)).tag(section)
                }
            }
            .pickerStyle(.segmented)
            .frame(maxWidth: 900)
            .padding(.horizontal, 24)
            .padding(.vertical, 12)
            .background(Color.surfacePrimary)

            Group {
                switch selectedSection {
                case .applications:
                    InstalledApplicationsUninstallView(collectionStore: collectionStore)
                case .homebrew:
                    HomebrewPackagesView()
                case .leftovers:
                    OrphanedLeftoversView()
                case .history:
                    RecentlyUninstalledView()
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(Color.surfacePrimary)
        .task {
            if finderUninstallCoordinator.request != nil {
                selectedSection = .applications
            }
        }
        .onChange(of: finderUninstallCoordinator.request?.id) { _, requestID in
            if requestID != nil { selectedSection = .applications }
        }
    }
}
