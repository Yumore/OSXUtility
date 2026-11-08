import SwiftUI

struct SoftwareUpdatePreferencesView: View {
    @ObservedObject var updateManager: OSXUtilityUpdateManager

    var body: some View {
        Section("OSXUtility Updates") {
            Toggle("Automatically Check for Updates", isOn: $updateManager.automaticallyChecksForUpdates)
                .disabled(!updateManager.isConfigured)
            Picker("Update Channel", selection: $updateManager.channel) {
                ForEach(OSXUtilityUpdateManager.Channel.allCases) { channel in
                    Text(ApplicationLanguage.localizedString(channel.title)).tag(channel)
                }
            }
            .disabled(!updateManager.isConfigured)
            HStack {
                Text(ApplicationLanguage.localizedString(updateManager.statusMessage))
                    .font(.caption)
                    .foregroundStyle(updateManager.isConfigured ? Color.textSecondary : Color.orange)
                Spacer()
                Button("Check for Updates…") { updateManager.checkForUpdates() }
                    .disabled(!updateManager.isConfigured)
            }
            if let feedURL = updateManager.feedURL {
                Text(feedURL.absoluteString)
                    .font(.caption2.monospaced())
                    .foregroundStyle(Color.textTertiary)
                    .textSelection(.enabled)
            }
        }
    }
}
