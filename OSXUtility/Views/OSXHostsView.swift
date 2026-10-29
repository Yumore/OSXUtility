import SwiftUI

struct OSXHostsView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @StateObject private var osxHostsManager = OSXHostsManager()

    private var isBusy: Bool {
        osxHostsManager.isUpdating || osxHostsManager.isRefreshingDNS
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                header
                actionsCard
                statusCard

                if !osxHostsManager.hostsPreview.isEmpty {
                    hostsCard
                }

                if let error = osxHostsManager.errorMessage {
                    Text(ApplicationLanguage.localizedString(error))
                        .font(.subheadline)
                        .foregroundStyle(Color.statusWarning)
                        .textSelection(.enabled)
                        .padding(16)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
                }
            }
            .frame(maxWidth: 900, alignment: .leading)
            .padding(24)
            .frame(maxWidth: .infinity, alignment: .top)
        }
        .background(Color.surfacePrimary)
        .navigationTitle(Text(ApplicationLanguage.localizedString("OSXHosts")))
    }

    private var header: some View {
        HStack(spacing: 14) {
            Image(systemName: "network")
                .font(.system(size: 30))
                .foregroundStyle(Color.brandPrimary)
                .frame(width: 56, height: 56)
                .background(Color.brandPrimary.opacity(0.12), in: RoundedRectangle(cornerRadius: 14))

            VStack(alignment: .leading, spacing: 4) {
                Text("OSXHosts")
                    .font(.largeTitle.bold())
                    .foregroundStyle(Color.textPrimary)
                Text("Update GitHub host mappings and refresh the macOS DNS cache.")
                    .font(.subheadline)
                    .foregroundStyle(Color.textSecondary)
            }
            Spacer()
        }
    }

    private var actionsCard: some View {
        VStack(alignment: .leading, spacing: 14) {
            Label("GitHub hosts source", systemImage: "link")
                .font(.headline)
                .foregroundStyle(Color.textPrimary)

            Link(OSXHostsManager.sourceURL.absoluteString, destination: OSXHostsManager.sourceURL)
                .font(.system(.caption, design: .monospaced))
                .foregroundStyle(Color.brandPrimary)

            HStack(spacing: 12) {
                Button {
                    Task {
                        await portsManager.withOperationLog(
                            "Update GitHub hosts and refresh DNS",
                            operation: { await osxHostsManager.updateHosts(using: portsManager) },
                            failureMessage: { _ in osxHostsManager.errorMessage }
                        )
                    }
                } label: {
                    Label("Update Hosts and Refresh DNS", systemImage: "arrow.down.to.line")
                }
                .buttonStyle(.themePrimary)
                .disabled(isBusy)

                Button {
                    Task {
                        await portsManager.withOperationLog(
                            "Refresh macOS DNS cache",
                            operation: { await osxHostsManager.refreshDNS(using: portsManager) },
                            failureMessage: { _ in osxHostsManager.errorMessage }
                        )
                    }
                } label: {
                    Label("Refresh DNS", systemImage: "arrow.clockwise")
                }
                .buttonStyle(.themeSecondary)
                .disabled(isBusy)
            }
        }
        .padding(18)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var statusCard: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 10) {
                if isBusy {
                    ProgressView().controlSize(.small)
                } else if osxHostsManager.errorMessage == nil {
                    Image(systemName: "checkmark.circle.fill")
                        .foregroundStyle(Color.statusSuccess)
                } else {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .foregroundStyle(Color.statusWarning)
                }

                Text(ApplicationLanguage.localizedString(osxHostsManager.statusMessage))
                    .font(.headline)
                    .foregroundStyle(Color.textPrimary)
            }

            if osxHostsManager.mappingCount > 0 {
                Text("\(osxHostsManager.mappingCount) GitHub host mappings loaded")
                    .font(.caption)
                    .foregroundStyle(Color.textSecondary)
            }

            if let lastUpdatedAt = osxHostsManager.lastUpdatedAt {
                Text("Last updated: \(lastUpdatedAt.formatted(date: .abbreviated, time: .shortened))")
                    .font(.caption)
                    .foregroundStyle(Color.textSecondary)
            }

            HStack(spacing: 14) {
                Link("Project documentation", destination: URL(string: "https://github.com/Licoy/fetch-github-hosts")!)
                Link("hosts.gitcdn.top", destination: URL(string: "https://hosts.gitcdn.top")!)
            }
            .font(.caption)
            .tint(Color.brandPrimary)
        }
        .padding(18)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var hostsCard: some View {
        VStack(alignment: .leading, spacing: 12) {
            Label("Downloaded mappings", systemImage: "text.alignleft")
                .font(.headline)
                .foregroundStyle(Color.textPrimary)

            ScrollView {
                Text(osxHostsManager.hostsPreview)
                    .font(.system(.caption, design: .monospaced))
                    .foregroundStyle(Color.textSecondary)
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(minHeight: 100, maxHeight: 320)
        }
        .padding(18)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }
}
