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
    
    var title: LocalizedStringKey {
        switch self {
        case .system: "Follow System"
        case .light: "Light"
        case .dark: "Dark"
        }
    }
}

@main
struct MacPortsUtilityApp: App {
    @StateObject private var portsManager = PortsManager()
    @StateObject private var finderUninstallCoordinator = FinderUninstallCoordinator()
    @StateObject private var softwareUpdateManager = OSXUtilityUpdateManager()
    @StateObject private var menuBarSettings: MenuBarMonitoringSettings
    @StateObject private var systemMetricsMonitor: SystemMetricsMonitor
    @StateObject private var menuBarStatusService: MenuBarStatusService
    @StateObject private var menuBarAgentService = MenuBarAgentService()
    @StateObject private var beagleXAutomationManager = BeagleXAutomationManager()
    @StateObject private var beagleXDesktopOverlayManager = BeagleXDesktopOverlayManager()
    @StateObject private var beagleXSecurityScheduler = BeagleXSecurityScheduler()
    @StateObject private var osxClearManager = OSXClearManager()
    @StateObject private var osxUnzipManager = OSXUnzipManager()
    @StateObject private var osxMotrixManager = OSXMotrixManager()
    @State private var isMenuBarExtraInserted = true
    @State private var showingInstallMacPorts = false
    @State private var showingAbout = false
    @AppStorage("appearanceMode") private var appearanceMode: AppearanceMode = .system
    @AppStorage("applicationLanguage") private var applicationLanguage = ApplicationLanguage.system.rawValue

    private var applicationLocale: Locale {
        ApplicationLanguage.locale(for: applicationLanguage)
    }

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
                .environmentObject(finderUninstallCoordinator)
                .environmentObject(softwareUpdateManager)
                .environmentObject(systemMetricsMonitor)
                .environmentObject(beagleXAutomationManager)
                .environmentObject(beagleXDesktopOverlayManager)
                .environmentObject(beagleXSecurityScheduler)
                .environmentObject(osxClearManager)
                .environmentObject(osxUnzipManager)
                .environmentObject(osxMotrixManager)
                .environment(\.locale, applicationLocale)
                .onOpenURL { url in
                    if url.isFileURL {
                        osxUnzipManager.openArchive(url)
                    } else {
                        finderUninstallCoordinator.receive(url)
                    }
                }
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
                .onChange(of: menuBarAgentService.isEnabled) { _, isEnabled in
                    isMenuBarExtraInserted = menuBarSettings.isEnabled && !isEnabled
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
                Button(ApplicationLanguage.localizedString("About OSXUtility")) {
                    showingAbout = true
                }
            }
            
            // Remove Show Tab Bar from View menu
            CommandGroup(replacing: .toolbar) { }
            
            CommandGroup(after: .appInfo) {
                Divider()
                Button(ApplicationLanguage.localizedString("Install MacPorts...")) {
                    openMacPortsDownload()
                }
                .keyboardShortcut("I", modifiers: [.command, .shift])
            }
            
            CommandGroup(replacing: .help) {
                Button(ApplicationLanguage.localizedString("MacPorts Guide")) {
                    if let url = URL(string: "https://guide.macports.org/") {
                        openExternalURL(url, operation: "Open MacPorts guide")
                    }
                }
                Button(ApplicationLanguage.localizedString("MacPorts Website")) {
                    if let url = URL(string: "https://www.macports.org/") {
                        openExternalURL(url, operation: "Open MacPorts website")
                    }
                }
                Divider()
                Button(ApplicationLanguage.localizedString("GitHub Repository")) {
                    if let url = URL(string: "https://github.com/Yumore/OSXUtility") {
                        openExternalURL(url, operation: "Open project GitHub repository")
                    }
                }
            }
            
            CommandGroup(after: .sidebar) {
                Divider()
                Button(ApplicationLanguage.localizedString("Refresh Installed Ports")) {
                    Task {
                        await portsManager.refreshInstalledPorts()
                    }
                }
                .keyboardShortcut("R", modifiers: .command)
                
                Button(ApplicationLanguage.localizedString("Sync Port Tree")) {
                    Task {
                        await portsManager.syncPortTree()
                    }
                }
                .keyboardShortcut("S", modifiers: [.command, .shift])
                
                Divider()
                Button(ApplicationLanguage.localizedString("Clear Console")) {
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
                menuBarAgentService: menuBarAgentService,
                softwareUpdateManager: softwareUpdateManager
            ) { enabled in
                isMenuBarExtraInserted = enabled && !menuBarAgentService.isEnabled
                if enabled {
                    Task { await menuBarAgentService.registerIfNeeded(using: portsManager) }
                }
            }
            .environment(\.locale, applicationLocale)
        }

        MenuBarExtra(isInserted: $isMenuBarExtraInserted) {
            MenuBarMetricsWindow()
                .environmentObject(menuBarSettings)
                .environmentObject(systemMetricsMonitor)
                .environmentObject(portsManager)
                .environment(\.locale, applicationLocale)
        } label: {
            MenuBarMetricsLabel()
                .environmentObject(menuBarStatusService)
                .environment(\.locale, applicationLocale)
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
