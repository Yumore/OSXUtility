import SwiftUI

struct ContentView: View {
    @EnvironmentObject var portsManager: PortsManager
    @EnvironmentObject private var finderUninstallCoordinator: FinderUninstallCoordinator
    @EnvironmentObject private var osxUnzipManager: OSXUnzipManager
    @EnvironmentObject private var beagleXAutomationManager: BeagleXAutomationManager
    @EnvironmentObject private var beagleXSecurityScheduler: BeagleXSecurityScheduler
    @SceneStorage("navigation.selectedItem") private var selectedNavItemRaw = NavigationItem.applications.rawValue
    @SceneStorage("console.isVisible") private var showingConsole = true
    @State private var columnVisibility: NavigationSplitViewVisibility = .all
    @AppStorage("applicationLanguage") private var applicationLanguage = ApplicationLanguage.system.rawValue

    private var applicationLocale: Locale {
        ApplicationLanguage.locale(for: applicationLanguage)
    }

    private var selectedNavItem: NavigationItem {
        NavigationItem(rawValue: selectedNavItemRaw) ?? .applications
    }

    private var selectedNavItemBinding: Binding<NavigationItem> {
        Binding(
            get: { selectedNavItem },
            set: { selectedNavItemRaw = $0.rawValue }
        )
    }
    
    var body: some View {
        NavigationSplitView(columnVisibility: $columnVisibility) {
            SidebarView(selectedItem: selectedNavItemBinding)
        } detail: {
            VStack(spacing: 0) {
                // Main content
                Group {
                    switch selectedNavItem {
                    case .applications:
                        ApplicationsWorkspaceView()
                    case .osxClam:
                        OSXClamView(securityScheduler: beagleXSecurityScheduler)
                    case .osxClear:
                        OSXClearView()
                    case .osxUnzip:
                        OSXUnzipView()
                    case .osxSnap:
                        OSXSnapView()
                    case .osxHosts:
                        OSXHostsView()
                    case .osxMotrix:
                        OSXMotrixView()
                    case .osxStats:
                        OSXStatsView()
                    case .smartAutomation:
                        BeagleXAutomationView(automationManager: beagleXAutomationManager)
                            .navigationTitle(Text(ApplicationLanguage.localizedString("Automation")))
                    case .launchItems:
                        BeagleXLaunchItemsView()
                            .navigationTitle(Text(ApplicationLanguage.localizedString("OSXLaunch")))
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                
                // Console panel
                if showingConsole {
                    ConsoleView()
                        .frame(height: 200)
                        .transition(.move(edge: .bottom))
                }
                
                // Status bar
                StatusBarView(showingConsole: $showingConsole)
            }
        }
        .navigationSplitViewStyle(.balanced)
        .tint(Color.brandPrimary)
        .onChange(of: finderUninstallCoordinator.request?.id) { _, requestID in
            if requestID != nil { selectedNavItemRaw = NavigationItem.applications.rawValue }
        }
        .onChange(of: osxUnzipManager.selectedArchive) { _, archive in
            if archive != nil { selectedNavItemRaw = NavigationItem.osxUnzip.rawValue }
        }
        .alert(
            portsManager.lastError == PortsManager.missingMacPortsInstallMessage
                || portsManager.lastError == PortsManager.missingHomebrewInstallMessage
                || portsManager.lastError == PortsManager.missingMasInstallMessage
                ? "Package Manager Required"
                : "Error",
            isPresented: Binding(
                get: { portsManager.lastError != nil },
                set: { if !$0 { portsManager.lastError = nil } }
            )
        ) {
            if portsManager.lastError == PortsManager.missingMacPortsInstallMessage {
                Button("Download MacPorts") {
                    if let url = URL(string: "https://www.macports.org/install.php") {
                        openExternalURL(url, operation: "Open MacPorts download page")
                    }
                    portsManager.lastError = nil
                }
            } else if portsManager.lastError == PortsManager.missingHomebrewInstallMessage {
                Button("Install Homebrew") {
                    if let url = URL(string: "https://brew.sh/") {
                        openExternalURL(url, operation: "Open Homebrew installation page")
                    }
                    portsManager.lastError = nil
                }
            } else if portsManager.lastError == PortsManager.missingMasInstallMessage {
                Button("mas Installation Guide") {
                    if let url = URL(string: "https://github.com/mas-cli/mas#installation") {
                        openExternalURL(url, operation: "Open mas installation guide")
                    }
                    portsManager.lastError = nil
                }
            }
            Button("OK", role: .cancel) {
                portsManager.lastError = nil
            }
        } message: {
            Text(ApplicationLanguage.localizedString(portsManager.lastError ?? ""))
        }
        .environment(\.locale, applicationLocale)
    }

    private func openExternalURL(_ url: URL, operation: String) {
        Task {
            await portsManager.withOperationLog(
                operation,
                operation: { await SystemWorkspaceService.open(url) },
                failureMessage: { opened in opened ? nil : "The link could not be opened." }
            )
        }
    }
}

// MARK: - Sidebar View

struct SidebarView: View {
    @Binding var selectedItem: NavigationItem
    @EnvironmentObject var portsManager: PortsManager
    
    var body: some View {
        List(selection: $selectedItem) {
            navigationLink(for: .applications)

            ForEach(NavigationItem.utilityItems) { item in
                navigationLink(for: item)
            }

            if portsManager.isMacPortsInstalled && !portsManager.installQueue.isEmpty {
                Text("Install Queue")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(Color.textSecondary)
                    .accessibilityAddTraits(.isHeader)

                ForEach(portsManager.installQueue) { port in
                    HStack {
                        Text(port.name)
                            .font(.caption)
                            .foregroundStyle(Color.textPrimary)
                        Spacer()
                        Button {
                            portsManager.removeFromInstallQueue([port])
                        } label: {
                            Image(systemName: "xmark.circle.fill")
                                .font(.caption)
                                .foregroundStyle(Color.textTertiary)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Remove \(port.name) from queue")
                    }
                    .draggable(port.name)
                }
                .onMove { source, destination in
                    portsManager.installQueue.move(fromOffsets: source, toOffset: destination)
                }

                HStack(spacing: 8) {
                    Button("Clear") {
                        portsManager.clearInstallQueue()
                    }
                    .buttonStyle(.plain)
                    .font(.caption)
                    .foregroundStyle(Color.textTertiary)
                    .accessibilityLabel("Clear install queue")

                    Spacer()

                    Button {
                        Task {
                            await portsManager.installQueuedPorts()
                        }
                    } label: {
                        Label("Install \(portsManager.installQueue.count)", systemImage: "arrow.down.circle.fill")
                            .font(.caption)
                    }
                    .buttonStyle(.themePrimary)
                    .disabled(portsManager.state.isLoading)
                    .accessibilityLabel("Install \(portsManager.installQueue.count) queued ports")
                }
                .padding(.top, 4)
            }
        }
        .listStyle(.sidebar)
        .navigationSplitViewColumnWidth(min: 180, ideal: 220, max: 280)
    }

    private func navigationLink(for item: NavigationItem) -> some View {
        NavigationLink(value: item) {
            Label {
                HStack {
                    Text(ApplicationLanguage.localizedString(item.rawValue))
                    Spacer()
                    if item == .applications && portsManager.outdatedApplicationsCount > 0 {
                        Text("\(portsManager.outdatedApplicationsCount)")
                            .font(.caption2)
                            .fontWeight(.semibold)
                            .padding(.horizontal, 8)
                            .padding(.vertical, 2)
                            .background(Color.brandAccent)
                            .foregroundStyle(Color.textOnAccent)
                            .clipShape(Capsule())
                    }
                    if item == .applications {
                        Text("\(portsManager.installedApplications.count)")
                            .font(.caption2)
                            .foregroundStyle(Color.textSecondary)
                    }
                }
            } icon: {
                Image(systemName: item.icon)
                    .foregroundStyle(item == .applications && portsManager.outdatedApplicationsCount > 0 ? Color.brandAccent : Color.brandPrimary)
            }
        }
    }
}

// MARK: - Status Bar View

struct StatusBarView: View {
    @EnvironmentObject var portsManager: PortsManager
    @Binding var showingConsole: Bool
    
    var body: some View {
        HStack {
            // Status indicator
            HStack(spacing: 8) {
                if portsManager.state.isLoading || !portsManager.activeOperationNames.isEmpty {
                    ProgressView()
                        .scaleEffect(0.6)
                        .frame(width: 14, height: 14)
                        .accessibilityLabel("Operation in progress")
                } else {
                    Circle()
                        .fill(statusColor)
                        .frame(width: 10, height: 10)
                        .shadow(color: statusColor.opacity(0.5), radius: 3)
                        .accessibilityLabel(portsManager.state == .idle ? "Ready" : "Error")
                }
                
                Text(statusMessage)
                    .font(.subheadline)
                    .fontWeight(.medium)
                    .foregroundStyle(Color.textSecondary)
            }
            
            Spacer()
            
            // Console toggle
            Button {
                withAnimation(.easeInOut(duration: 0.2)) {
                    showingConsole.toggle()
                }
            } label: {
                Label("Console", systemImage: showingConsole ? "chevron.down" : "chevron.up")
                    .font(.subheadline)
                    .fontWeight(.medium)
            }
            .buttonStyle(.plain)
            .foregroundStyle(Color.textSecondary)
            .accessibilityLabel(showingConsole ? "Hide Console" : "Show Console")
            .accessibilityHint("Toggles the console output panel")
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .background(.regularMaterial)
    }
    
    private var statusColor: Color {
        if !portsManager.activeOperationNames.isEmpty { return Color.brandAmber }
        switch portsManager.state {
        case .idle:
            return Color.statusSuccess
        case .error:
            return Color.statusError
        default:
            return Color.brandAmber
        }
    }

    private var statusMessage: String {
        if portsManager.state.isLoading {
            return ApplicationLanguage.localizedString(portsManager.state.statusMessage)
        }
        if let operation = portsManager.activeOperationNames.last {
            return ApplicationLanguage.localizedString(operation)
        }
        return ApplicationLanguage.localizedString(portsManager.state.statusMessage)
    }
}

// MARK: - Console View

struct ConsoleView: View {
    @EnvironmentObject var portsManager: PortsManager
    
    var body: some View {
        VStack(spacing: 0) {
            Rectangle()
                .fill(Color.surfaceSecondary)
                .frame(height: 1)
            
            HStack {
                Text("Console")
                    .font(.subheadline)
                    .fontWeight(.semibold)
                    .foregroundStyle(Color.textPrimary)
                    .help("Operation log file: \(OperationLogFile.shared.fileURL.path)")
                
                Spacer()
                
                Button {
                    portsManager.clearConsole()
                } label: {
                    Image(systemName: "trash")
                        .font(.subheadline)
                }
                .buttonStyle(.plain)
                .foregroundStyle(Color.textSecondary)
                .accessibilityLabel("Clear Console")
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
            .background(.regularMaterial)
            
            ScrollViewReader { proxy in
                ScrollView {
                    VStack(spacing: 0) {
                        Text(portsManager.consoleOutput)
                            .font(.system(.caption, design: .monospaced))
                            .foregroundStyle(Color.textPrimary)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .textSelection(.enabled)
                            .padding(12)
                        
                        Color.clear
                            .frame(height: 1)
                            .id("console-bottom")
                    }
                }
                .background(Color.surfaceElevated)
                .onAppear {
                    proxy.scrollTo("console-bottom", anchor: .bottom)
                }
                .onChange(of: portsManager.consoleOutput) { _, _ in
                    proxy.scrollTo("console-bottom", anchor: .bottom)
                }
            }
        }
    }
}

#Preview {
    ContentView()
        .environmentObject(PortsManager())
        .frame(width: 900, height: 600)
}
