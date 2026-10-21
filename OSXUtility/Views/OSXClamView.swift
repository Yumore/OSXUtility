import SwiftUI

struct OSXClamView: View {
    @StateObject private var securityManager = BeaglexManager()
    @StateObject private var clamAVManager = ClamAVManager()
    @State private var selectedSection: OSXClamSection = .security

    var body: some View {
        VStack(spacing: 0) {
            Picker("OSXClam section", selection: $selectedSection) {
                ForEach(OSXClamSection.allCases, id: \.self) { section in
                    Text(section.rawValue).tag(section)
                }
            }
            .pickerStyle(.segmented)
            .frame(maxWidth: 360)
            .padding(.horizontal, 24)
            .padding(.vertical, 14)

            Group {
                switch selectedSection {
                case .security:
                    BeaglexView(
                        beaglexManager: securityManager,
                        clamAVManager: clamAVManager,
                        onOpenClamAV: { selectedSection = .clamAV }
                    )
                case .clamAV:
                    ClamAVView(clamAVManager: clamAVManager)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(Color.surfacePrimary)
        .navigationTitle("OSXClam")
    }
}

private enum OSXClamSection: String, CaseIterable {
    case security = "Security Scan"
    case clamAV = "ClamAV"
}
