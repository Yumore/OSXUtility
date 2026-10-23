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
    @StateObject private var beagleXAutomationManager = BeagleXAutomationManager()
    @StateObject private var beagleXDesktopOverlayManager = BeagleXDesktopOverlayManager()
    @StateObject private var beagleXSecurityScheduler = BeagleXSecurityScheduler()
    @StateObject private var osxClearManager = OSXClearManager()
    @State private var isMenuBarExtraInserted = true
    @State private var showingInstallMacPorts = false
    @State private var showingAbout = false
    @AppStorage("appearanceMode") private var appearanceMode: AppearanceMode = .system

    init() {
        let settings = MenuBarMonitoringSettings()
        _menuBarSettings = StateObject(wrappedValue: settings)
        _systemMetricsMonitor = StateObject(wrappedValue: SystemMetricsMonitor(settings: settings))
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
                .frame(minWidth: 900, minHeight: 600)
                .preferredColorScheme(appearanceMode.colorScheme)
                .onAppear {
                    beagleXAutomationManager.startMonitoring(using: portsManager, metricsMonitor: systemMetricsMonitor)
                    beagleXDesktopOverlayManager.configure(metricsMonitor: systemMetricsMonitor)
                    beagleXSecurityScheduler.startScheduleLoop(using: portsManager)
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
                        NSWorkspace.shared.open(url)
                    }
                }
                Button("MacPorts Website") {
                    if let url = URL(string: "https://www.macports.org/") {
                        NSWorkspace.shared.open(url)
                    }
                }
                Divider()
                Button("GitHub Repository") {
                    if let url = URL(string: "https://github.com/Zittersplitter/MacPortsUtility") {
                        NSWorkspace.shared.open(url)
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
                securityScheduler: beagleXSecurityScheduler
            ) { enabled in
                isMenuBarExtraInserted = enabled
            }
        }

        MenuBarExtra(isInserted: $isMenuBarExtraInserted) {
            MenuBarMetricsWindow()
                .environmentObject(menuBarSettings)
                .environmentObject(systemMetricsMonitor)
                .environmentObject(portsManager)
        } label: {
            MenuBarMetricsLabel()
                .environmentObject(menuBarSettings)
                .environmentObject(systemMetricsMonitor)
        }
        .menuBarExtraStyle(.window)
    }
    
    private func openMacPortsDownload() {
        if let url = URL(string: "https://www.macports.org/install.php") {
            NSWorkspace.shared.open(url)
        }
    }
}
