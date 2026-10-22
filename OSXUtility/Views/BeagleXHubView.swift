import SwiftUI

struct BeagleXHubView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @EnvironmentObject private var metricsMonitor: SystemMetricsMonitor
    @EnvironmentObject private var automationManager: BeagleXAutomationManager
    @ObservedObject var securityScheduler: BeagleXSecurityScheduler
    @State private var selectedFeature: BeagleXFeature = .monitoring

    var body: some View {
        HStack(spacing: 0) {
            featureSidebar
            Divider()
            featureContent
        }
        .background(Color.surfacePrimary)
        .navigationTitle("BeagleX")
    }

    private var featureSidebar: some View {
        VStack(alignment: .leading, spacing: 5) {
            Text("BEAGLEX TOOLS")
                .font(.caption.weight(.semibold))
                .foregroundStyle(Color.textTertiary)
                .padding(.horizontal, 12)
                .padding(.top, 18)
                .padding(.bottom, 8)

            ForEach(BeagleXFeature.allCases) { feature in
                Button {
                    selectedFeature = feature
                } label: {
                    Label(feature.rawValue, systemImage: feature.icon)
                        .font(.subheadline)
                        .foregroundStyle(selectedFeature == feature ? Color.textOnAccent : Color.textPrimary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 8)
                        .background(selectedFeature == feature ? Color.brandPrimary : .clear, in: RoundedRectangle(cornerRadius: 8))
                }
                .buttonStyle(.plain)
            }
            Spacer()
            Text("OSXClam and OSXStats remain available as separate sidebar entries.")
                .font(.caption2)
                .foregroundStyle(Color.textTertiary)
                .fixedSize(horizontal: false, vertical: true)
                .padding(12)
        }
        .padding(.horizontal, 8)
        .frame(width: 195)
        .background(Color.surfaceSecondary.opacity(0.65))
    }

    @ViewBuilder
    private var featureContent: some View {
        Group {
            switch selectedFeature {
            case .monitoring:
                BeagleXMemoryMonitorView(automationManager: automationManager)
            case .automation:
                BeagleXAutomationView(automationManager: automationManager)
            case .security:
                BeagleXSecurityView(scheduler: securityScheduler)
            case .cacheCleaner:
                BeagleXCacheCleanerView()
            case .largeFiles:
                BeagleXLargeFilesView()
            case .uninstaller:
                BeagleXUninstallerView()
            case .launchItems:
                BeagleXLaunchItemsView()
            case .settings:
                BeagleXSettingsView(automationManager: automationManager, securityScheduler: securityScheduler)
            }
        }
        .environmentObject(automationManager)
    }
}
