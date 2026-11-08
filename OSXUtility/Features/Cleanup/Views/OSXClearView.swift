import SwiftUI

struct OSXClearView: View {
    @EnvironmentObject private var clearManager: OSXClearManager
    @SceneStorage("osxClear.selectedSection") private var selectedSectionRaw = Section.cleaner.rawValue

    private var selectedSection: Section {
        Section(rawValue: selectedSectionRaw) ?? .cleaner
    }

    private var selectedSectionBinding: Binding<Section> {
        Binding(
            get: { selectedSection },
            set: { selectedSectionRaw = $0.rawValue }
        )
    }

    private enum Section: String, CaseIterable, Identifiable {
        case cleaner = "Cleaner"
        case storage = "Storage"
        case leftovers = "Leftover Scanner"

        var id: Self { self }
    }

    var body: some View {
        VStack(spacing: 0) {
            Picker("OSXClear Tool", selection: selectedSectionBinding) {
                ForEach(Section.allCases) { section in
                    Text(ApplicationLanguage.localizedString(section.rawValue)).tag(section)
                }
            }
            .pickerStyle(.segmented)
            .frame(maxWidth: 620)
            .padding(.horizontal, 24)
            .padding(.vertical, 12)
            .background(Color.surfacePrimary)

            Group {
                switch selectedSection {
                case .cleaner:
                    BeagleXCacheCleanerView(manager: clearManager)
                case .storage:
                    BeagleXLargeFilesView()
                case .leftovers:
                    OrphanedLeftoversView()
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(Color.surfacePrimary)
        .navigationTitle(Text(ApplicationLanguage.localizedString("OSXClear")))
    }
}
