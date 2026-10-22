import ServiceManagement
import SwiftUI

struct BeagleXSettingsView: View {
    @EnvironmentObject private var desktopOverlayManager: BeagleXDesktopOverlayManager
    @ObservedObject var automationManager: BeagleXAutomationManager
    @ObservedObject var securityScheduler: BeagleXSecurityScheduler
    @State private var startsAtLogin = false
    @State private var message: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                VStack(alignment: .leading, spacing: 4) {
                    Text("BeagleX Settings").font(.largeTitle.bold()).foregroundStyle(Color.textPrimary)
                    Text("Automation and security options for the BeagleX feature area.")
                        .font(.subheadline).foregroundStyle(Color.textSecondary)
                }
                VStack(alignment: .leading, spacing: 14) {
                    Label("Automation", systemImage: "waveform.path.ecg").font(.headline)
                    Toggle("Automatically purge memory at Critical or Emergency", isOn: $automationManager.autoPurgeEnabled)
                    Text("This action is off by default, requires administrator authorization, and uses a five minute cooldown.")
                        .font(.caption).foregroundStyle(Color.textTertiary)
                }
                .padding(18)
                .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))

                VStack(alignment: .leading, spacing: 14) {
                    Label("Desktop Overlay", systemImage: "rectangle.inset.filled")
                        .font(.headline)
                    Toggle("Show CPU, RAM, and network on the desktop", isOn: $desktopOverlayManager.isEnabled)
                    Text("A small always-on-top panel stays visible across Spaces. It does not take keyboard focus.")
                        .font(.caption).foregroundStyle(Color.textTertiary)
                }
                .padding(18)
                .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))

                VStack(alignment: .leading, spacing: 14) {
                    Label("Scheduled Security Scan", systemImage: "clock").font(.headline)
                    Picker("Schedule", selection: $securityScheduler.schedule) {
                        ForEach(BeagleXSecurityScheduler.Schedule.allCases) { schedule in Text(schedule.rawValue).tag(schedule) }
                    }
                    .pickerStyle(.segmented)
                    Text("Scans run while OSXUtility is open. The next due scan starts within one minute.")
                        .font(.caption).foregroundStyle(Color.textTertiary)
                }
                .padding(18)
                .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))

                VStack(alignment: .leading, spacing: 14) {
                    Label("Login Item", systemImage: "power").font(.headline)
                    Toggle("Start OSXUtility when I log in", isOn: $startsAtLogin)
                        .onChange(of: startsAtLogin) { _, enabled in updateLoginItem(enabled: enabled) }
                    Text(loginItemStatus)
                        .font(.caption).foregroundStyle(Color.textTertiary)
                    if let message {
                        Text(message).font(.caption).foregroundStyle(Color.statusWarning)
                    }
                }
                .padding(18)
                .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
            }
            .frame(maxWidth: 900, alignment: .leading)
            .padding(24)
            .frame(maxWidth: .infinity, alignment: .top)
        }
        .background(Color.surfacePrimary)
        .onAppear { startsAtLogin = SMAppService.mainApp.status == .enabled }
    }

    private var loginItemStatus: String {
        switch SMAppService.mainApp.status {
        case .enabled: "OSXUtility is registered as a login item."
        case .requiresApproval: "Approve OSXUtility in System Settings → General → Login Items."
        case .notRegistered: "OSXUtility will not start automatically."
        case .notFound: "OSXUtility's login item service could not be found in this app bundle."
        @unknown default: "macOS login item status is unavailable."
        }
    }

    private func updateLoginItem(enabled: Bool) {
        do {
            if enabled {
                try SMAppService.mainApp.register()
            } else {
                try SMAppService.mainApp.unregister()
            }
            message = nil
        } catch {
            startsAtLogin = SMAppService.mainApp.status == .enabled
            message = error.localizedDescription
        }
    }
}
