import SwiftUI

enum AppearanceMode: String, CaseIterable {
    case system = "System"
    case light = "Light"
    case dark = "Dark"
    
    var colorScheme: ColorScheme? {
        switch self {
        case .system: return nil
        case .light: return .light
        case .dark: return .dark
        }
    }
    
    var title: String {
        switch self {
        case .system: return "跟随系统"
        case .light: return "浅色"
        case .dark: return "深色"
        }
    }
}

@main
struct MacPortsUtilityApp: App {
    @StateObject private var portsManager = PortsManager()
    @StateObject private var menuBarSettings: MenuBarMonitoringSettings
    @StateObject private var systemMetricsMonitor: SystemMetricsMonitor
    @StateObject private var menuBarStatusService: MenuBarStatusService
    @StateObject private var menuBarAgentService = MenuBarAgentService()
    @StateObject private var beagleXAutomationManager = BeagleXAutomationManager()
    @StateObject private var beagleXDesktopOverlayManager = BeagleXDesktopOverlayManager()
    @StateObject private var beagleXSecurityScheduler = BeagleXSecurityScheduler()
    @StateObject private var osxClearManager = OSXClearManager()
    @StateObject private var osxMotrixManager = OSXMotrixManager()
    @State private var isMenuBarExtraInserted = true
    @State private var showingInstallMacPorts = false
    @State private var showingAbout = false
    @AppStorage("appearanceMode") private var appearanceMode: AppearanceMode = .system

    init() {
        let settings = MenuBarMonitoringSettings()
        let monitor = SystemMetricsMonitor(settings: settings)
        _menuBarSettings = StateObject(wrappedValue: settings)
        _systemMetricsMonitor = StateObject(wrappedValue: monitor)
        _menuBarStatusService = StateObject(wrappedValue: MenuBarStatusService(settings: settings, monitor: monitor))
        _isMenuBarExtraInserted = State(initialValue: settings.isEnabled)
    }
    
    var body: some Scene {
        WindowGroup(id: "main") {
            ContentView()
                .environmentObject(portsManager)
                .environmentObject(systemMetricsMonitor)
                .environmentObject(beagleXAutomationManager)
                .environmentObject(beagleXDesktopOverlayManager)
                .environmentObject(beagleXSecurityScheduler)
                .environmentObject(osxClearManager)
                .environmentObject(osxMotrixManager)
                .frame(minWidth: 900, minHeight: 600)
                .preferredColorScheme(appearanceMode.colorScheme)
                .onAppear {
                    beagleXAutomationManager.startMonitoring(using: portsManager, metricsMonitor: systemMetricsMonitor)
                    beagleXDesktopOverlayManager.configure(metricsMonitor: systemMetricsMonitor)
                    beagleXSecurityScheduler.startScheduleLoop(using: portsManager)
                    Task {
                        await menuBarAgentService.checkOnLaunch(
                            using: portsManager,
                            settings: menuBarSettings
                        )
                    }
                }
                .onChange(of: menuBarAgentService.status) { _, status in
                    isMenuBarExtraInserted = menuBarSettings.isEnabled && status != .enabled
                }
                .sheet(isPresented: $showingAbout) {
                    AboutView()
                }
        }
        .windowStyle(.automatic)
        .windowToolbarStyle(.unified)
        .commands {
            // Replace default About menu item
            CommandGroup(replacing: .appInfo) {
                Button("About OSXUtility") {
                    showingAbout = true
                }
            }
            
            // Remove Show Tab Bar from View menu
            CommandGroup(replacing: .toolbar) { }
            
            CommandGroup(after: .appInfo) {
                Divider()
                Button("Install MacPorts...") {
                    openMacPortsDownload()
                }
                .keyboardShortcut("I", modifiers: [.command, .shift])
            }
            
            CommandGroup(replacing: .help) {
                Button("MacPorts Guide") {
                    if let url = URL(string: "https://guide.macports.org/") {
                        openExternalURL(url, operation: "Open MacPorts guide")
                    }
                }
                Button("MacPorts Website") {
                    if let url = URL(string: "https://www.macports.org/") {
                        openExternalURL(url, operation: "Open MacPorts website")
                    }
                }
                Divider()
                Button("GitHub Repository") {
                    if let url = URL(string: "https://github.com/Zittersplitter/MacPortsUtility") {
                        openExternalURL(url, operation: "Open project GitHub repository")
                    }
                }
            }
            
            CommandGroup(after: .sidebar) {
                Divider()
                Button("Refresh") {
                    Task {
                        await portsManager.refreshInstalledPorts()
                    }
                }
                .keyboardShortcut("R", modifiers: .command)
                
                Button("Sync Port Tree") {
                    Task {
                        await portsManager.syncPortTree()
                    }
                }
                .keyboardShortcut("S", modifiers: [.command, .shift])
                
                Divider()
                Button("Clear Console") {
                    portsManager.clearConsole()
                }
                .keyboardShortcut("K", modifiers: .command)
            }
        }

        Settings {
            MonitoringPreferencesView(
                settings: menuBarSettings,
                portsManager: portsManager,
                automationManager: beagleXAutomationManager,
                desktopOverlayManager: beagleXDesktopOverlayManager,
                securityScheduler: beagleXSecurityScheduler,
                menuBarAgentService: menuBarAgentService
            ) { enabled in
                isMenuBarExtraInserted = enabled && !menuBarAgentService.isEnabled
                if enabled {
                    Task { await menuBarAgentService.registerIfNeeded(using: portsManager) }
                }
            }
        }

        MenuBarExtra(isInserted: $isMenuBarExtraInserted) {
            MenuBarMetricsWindow()
                .environmentObject(menuBarSettings)
                .environmentObject(systemMetricsMonitor)
                .environmentObject(portsManager)
        } label: {
            MenuBarMetricsLabel()
                .environmentObject(menuBarStatusService)
        }
        .menuBarExtraStyle(.window)
    }
    
    private func openMacPortsDownload() {
        if let url = URL(string: "https://www.macports.org/install.php") {
            openExternalURL(url, operation: "Open MacPorts download page")
        }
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
