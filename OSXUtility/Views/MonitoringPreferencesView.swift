import ServiceManagement
import SwiftUI

struct MonitoringPreferencesView: View {
    private enum MacPortsSourcePreset: String, CaseIterable {
        case official
        case tsinghua
        case custom

        var title: LocalizedStringKey {
            switch self {
            case .official: "Official MacPorts Source"
            case .tsinghua: "Tsinghua University Mirror"
            case .custom: "Custom Source"
            }
        }

        var sourceURL: String? {
            switch self {
            case .official: "rsync://rsync.macports.org/macports/release/tarballs/ports.tar"
            case .tsinghua: "rsync://mirrors.tuna.tsinghua.edu.cn/macports/release/tarballs/ports.tar"
            case .custom: nil
            }
        }
    }

    private enum AppStoreRegion: String, CaseIterable, Identifiable {
        case unitedStates = "us"
        case mainlandChina = "cn"
        case taiwan = "tw"
        case japan = "jp"
        case unitedKingdom = "gb"
        case canada = "ca"
        case australia = "au"

        var id: String { rawValue }

        var title: LocalizedStringKey {
            switch self {
            case .unitedStates: "United States"
            case .mainlandChina: "Mainland China"
            case .taiwan: "Taiwan"
            case .japan: "Japan"
            case .unitedKingdom: "United Kingdom"
            case .canada: "Canada"
            case .australia: "Australia"
            }
        }
    }

    @ObservedObject var settings: MenuBarMonitoringSettings
    @ObservedObject var portsManager: PortsManager
    @ObservedObject var automationManager: BeagleXAutomationManager
    @ObservedObject var desktopOverlayManager: BeagleXDesktopOverlayManager
    @ObservedObject var securityScheduler: BeagleXSecurityScheduler
    @ObservedObject var menuBarAgentService: MenuBarAgentService
    @ObservedObject var softwareUpdateManager: OSXUtilityUpdateManager
    var onMonitoringEnabledChanged: (Bool) -> Void = { _ in }
    @AppStorage("appearanceMode") private var appearanceMode: AppearanceMode = .system
    @AppStorage("applicationLanguage") private var applicationLanguage = ApplicationLanguage.system.rawValue
    @AppStorage("applicationUpdateStoreRegion") private var applicationUpdateStoreRegion = AppStoreRegion.unitedStates.rawValue
    @State private var administratorPassword = ""
    @State private var isSavingPassword = false
    @State private var passwordStatus: String?
    @State private var passwordStatusIsError = false
    @State private var selectedMacPortsSourcePreset: MacPortsSourcePreset = .official
    @State private var customMacPortsSource = ""
    @State private var currentMacPortsSource = ""
    @State private var isApplyingMacPortsSource = false
    @State private var macPortsSourceStatus: String?
    @State private var macPortsSourceStatusIsError = false
    @State private var startsAtLogin = false
    @State private var isUpdatingLoginItem = false
    @State private var loginItemServiceStatus: SMAppService.Status = .notRegistered
    @State private var loginItemMessage: String?

    private var applicationLocale: Locale {
        ApplicationLanguage.locale(for: applicationLanguage)
    }

    var body: some View {
        Form {
            Section("Appearance") {
                Picker("Theme", selection: $appearanceMode) {
                    ForEach(AppearanceMode.allCases, id: \.self) { mode in
                        Text(mode.title).tag(mode)
                    }
                }
                .pickerStyle(.segmented)
            }

            Section("Language") {
                Picker("Application Language", selection: $applicationLanguage) {
                    ForEach(ApplicationLanguage.allCases) { language in
                        Text(language == .system
                            ? ApplicationLanguage.localizedString("Follow System")
                            : language.nativeName
                        ).tag(language.rawValue)
                    }
                }
                .pickerStyle(.menu)
            }

            Section("Administrator Password") {
                if portsManager.hasSavedAdministratorPassword {
                    Label("Administrator password saved", systemImage: "key.fill")
                        .foregroundStyle(.secondary)
                }

                SecureField("Enter administrator password", text: $administratorPassword)
                    .textContentType(.password)

                HStack {
                    Button(portsManager.hasSavedAdministratorPassword ? "Update Password" : "Remember Password") {
                        saveAdministratorPassword()
                    }
                    .disabled(administratorPassword.isEmpty || isSavingPassword)

                    if portsManager.hasSavedAdministratorPassword {
                        Button("Forget Password", role: .destructive) {
                            forgetAdministratorPassword()
                        }
                        .disabled(isSavingPassword)
                    }

                    if isSavingPassword {
                        ProgressView()
                            .controlSize(.small)
                    }
                }

                Text("The password is stored securely in the macOS Keychain and used for MacPorts installs, uninstalls, upgrades, and syncs.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)

                if let passwordStatus {
                    Text(ApplicationLanguage.localizedString(passwordStatus))
                        .font(.caption)
                        .foregroundStyle(passwordStatusIsError ? Color.red : Color.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }

            Section("MacPorts Sources") {
                Picker("Port Source", selection: $selectedMacPortsSourcePreset) {
                    ForEach(MacPortsSourcePreset.allCases, id: \.self) { preset in
                        Text(preset.title).tag(preset)
                    }
                }

                if selectedMacPortsSourcePreset == .custom {
                    TextField("rsync://, https://, or file:// URL", text: $customMacPortsSource)
                        .textFieldStyle(.roundedBorder)
                }

                HStack(alignment: .top) {
                    Text("Current Default Source")
                    Spacer(minLength: 12)
                    Text(currentMacPortsSource.isEmpty
                         ? ApplicationLanguage.localizedString("Could not read sources.conf")
                         : currentMacPortsSource)
                        .font(.caption.monospaced())
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.trailing)
                        .textSelection(.enabled)
                }

                Text("Switching updates MacPorts sources.conf and immediately syncs the port list. Custom sources support rsync, HTTP, HTTPS, or a local file URL.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)

                Button {
                    applyMacPortsSource()
                } label: {
                    HStack(spacing: 8) {
                        if isApplyingMacPortsSource {
                            ProgressView()
                                .controlSize(.small)
                        }
                        Text(isApplyingMacPortsSource ? "Switching and Syncing…" : "Switch and Sync")
                    }
                }
                .disabled(
                    !portsManager.isMacPortsInstalled
                        || portsManager.state.isLoading
                        || isApplyingMacPortsSource
                        || selectedMacPortsSourceURL.isEmpty
                )

                if let macPortsSourceStatus {
                    Text(ApplicationLanguage.localizedString(macPortsSourceStatus))
                        .font(.caption)
                        .foregroundStyle(macPortsSourceStatusIsError ? Color.red : Color.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }

            Section("Application Updates") {
                Picker("App Store Region", selection: $applicationUpdateStoreRegion) {
                    ForEach(AppStoreRegion.allCases) { region in
                        Text(region.title).tag(region.rawValue)
                    }
                }
                Text("The selected storefront is used when checking App Store app versions.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            SoftwareUpdatePreferencesView(updateManager: softwareUpdateManager)

            Section("Menu Bar Monitoring") {
                Toggle("Enable Menu Bar Monitoring", isOn: Binding(
                    get: { settings.isEnabled },
                    set: { isEnabled in
                        settings.isEnabled = isEnabled
                        onMonitoringEnabledChanged(isEnabled)
                    }
                ))
                Text("Show live system metrics in the macOS menu bar.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                HStack {
                    Text(ApplicationLanguage.localizedString(menuBarAgentService.statusDescription))
                        .font(.caption)
                    Spacer()
                    if menuBarAgentService.isChecking {
                        ProgressView().controlSize(.small)
                    }
                }
                if let errorMessage = menuBarAgentService.errorMessage {
                    Text(ApplicationLanguage.localizedString(errorMessage))
                        .font(.caption)
                        .foregroundStyle(.red)
                }
                HStack {
                    if !menuBarAgentService.isEnabled
                        && (menuBarAgentService.status == .notRegistered
                            || menuBarAgentService.status == .notFound) {
                        Button("Install Menu Bar Service") {
                            Task { await menuBarAgentService.register(using: portsManager) }
                        }
                        .disabled(menuBarAgentService.isChecking)
                    } else if menuBarAgentService.status == .requiresApproval {
                        Button("Open Login Items Settings") {
                            menuBarAgentService.openApprovalSettings()
                        }
                    }
                    Button("Check Again") {
                        Task { await menuBarAgentService.refreshStatus(using: portsManager) }
                    }
                    .disabled(menuBarAgentService.isChecking)
                }
            }

            Section("Displayed Metrics") {
                ForEach(MenuBarMetric.allCases) { metric in
                    Toggle(ApplicationLanguage.localizedString(metric.title), isOn: settings.binding(for: metric))
                        .disabled(!settings.isEnabled)
                }
            }

            Section("BeagleX Tools") {
                Toggle("Automatically Purge at Critical Memory Pressure", isOn: $automationManager.autoPurgeEnabled)
                    .disabled(automationManager.isLoadingPersistedState)
                Text("Automatic purge is off by default. Enabling it requires administrator authorization and uses a five-minute cooldown.")
                    .font(.caption)
                    .foregroundStyle(.secondary)

                Toggle("Show CPU, Memory, and Network on Desktop", isOn: $desktopOverlayManager.isEnabled)
                Text("The desktop overlay stays visible across Spaces and does not take keyboard focus.")
                    .font(.caption)
                    .foregroundStyle(.secondary)

                Picker("Scheduled Security Scan", selection: $securityScheduler.schedule) {
                    ForEach(BeagleXSecurityScheduler.Schedule.allCases) { schedule in
                        Text(ApplicationLanguage.localizedString(schedule.rawValue)).tag(schedule)
                    }
                }
                Text("Scheduled scans run while OSXUtility is open.")
                    .font(.caption)
                    .foregroundStyle(.secondary)

                Toggle("Start OSXUtility at Login", isOn: $startsAtLogin)
                    .disabled(isUpdatingLoginItem)
                    .onChange(of: startsAtLogin) { _, enabled in updateLoginItem(enabled: enabled) }
                if isUpdatingLoginItem {
                    ProgressView("Updating Login Item…")
                        .font(.caption)
                }
                Text(ApplicationLanguage.localizedString(loginItemStatus))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                if let loginItemMessage {
                    Text(ApplicationLanguage.localizedString(loginItemMessage))
                        .font(.caption)
                        .foregroundStyle(Color.red)
                }
            }

            Text("GPU, temperature, and fan readings depend on sensors exposed by the graphics driver. Unsupported hardware displays --.")
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .formStyle(.grouped)
        .padding(.top, 8)
        .frame(minWidth: 460, minHeight: 660)
        .onChange(of: menuBarAgentService.isEnabled) { _, _ in
            onMonitoringEnabledChanged(settings.isEnabled)
        }
        .task {
            let status = await Task.detached(priority: .utility) {
                SMAppService.mainApp.status
            }.value
            loginItemServiceStatus = status
            startsAtLogin = status == .enabled
            currentMacPortsSource = await portsManager.reloadMacPortsSource()
            loadMacPortsSourceSelection()
        }
        .environment(\.locale, applicationLocale)
    }

    private var loginItemStatus: String {
        switch loginItemServiceStatus {
        case .enabled: "OSXUtility is registered as a login item."
        case .requiresApproval: "Approve OSXUtility in System Settings → General → Login Items."
        case .notRegistered: "OSXUtility will not start at login."
        case .notFound: "The login item service is missing from this app bundle."
        @unknown default: "macOS login item status is unavailable."
        }
    }

    private func updateLoginItem(enabled: Bool) {
        isUpdatingLoginItem = true
        loginItemMessage = nil
        OperationLogFile.shared.record("[操作] \(enabled ? "注册" : "移除") OSXUtility 登录项：开始")
        Task {
            let (errorMessage, status) = await Task.detached(priority: .userInitiated) {
                do {
                    if enabled {
                        try SMAppService.mainApp.register()
                    } else {
                        try SMAppService.mainApp.unregister()
                    }
                    return (nil as String?, SMAppService.mainApp.status)
                } catch {
                    return (error.localizedDescription, SMAppService.mainApp.status)
                }
            }.value
            loginItemServiceStatus = status
            isUpdatingLoginItem = false
            if let errorMessage {
                startsAtLogin = status == .enabled
                loginItemMessage = errorMessage
                OperationLogFile.shared.record("[操作] \(enabled ? "注册" : "移除") OSXUtility 登录项：失败，\(errorMessage)")
            } else {
                loginItemMessage = nil
                OperationLogFile.shared.record("[操作] \(enabled ? "注册" : "移除") OSXUtility 登录项：完成")
            }
        }
    }

    private var selectedMacPortsSourceURL: String {
        selectedMacPortsSourcePreset.sourceURL ?? customMacPortsSource.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private func loadMacPortsSourceSelection() {
        customMacPortsSource = currentMacPortsSource
        selectedMacPortsSourcePreset = MacPortsSourcePreset.allCases.first {
            $0.sourceURL == currentMacPortsSource
        } ?? .custom
    }

    private func applyMacPortsSource() {
        let source = selectedMacPortsSourceURL
        guard !source.isEmpty else { return }
        guard source != currentMacPortsSource else {
            macPortsSourceStatus = "This source is already selected."
            macPortsSourceStatusIsError = false
            return
        }

        macPortsSourceStatus = nil
        isApplyingMacPortsSource = true
        Task {
            defer { isApplyingMacPortsSource = false }
            let operationFailure = await portsManager.withOperationLog(
                "Switch MacPorts source to \(source)",
                operation: {
                    await portsManager.switchMacPortsSource(to: source)
                    if case .error(let message) = portsManager.state { return message }
                    return nil
                },
                failureMessage: { $0 }
            )
            currentMacPortsSource = await portsManager.reloadMacPortsSource()

            if let operationFailure {
                macPortsSourceStatus = operationFailure
                macPortsSourceStatusIsError = true
            } else if case .error(let message) = portsManager.state {
                macPortsSourceStatus = message
                macPortsSourceStatusIsError = true
            } else if currentMacPortsSource == source {
                macPortsSourceStatus = "Source switched and the MacPorts port list was synchronized."
                macPortsSourceStatusIsError = false
            } else {
                macPortsSourceStatus = "Source switch did not finish. Check the console log."
                macPortsSourceStatusIsError = true
            }
        }
    }

    private func saveAdministratorPassword() {
        let password = administratorPassword
        isSavingPassword = true
        passwordStatus = nil

        Task {
            defer { isSavingPassword = false }
            do {
                try await portsManager.withOperationLog("Verify and save administrator password") {
                    try await portsManager.rememberAdministratorPassword(password)
                }
                administratorPassword = ""
                passwordStatus = "Password verified and saved. MacPorts operations will use it automatically."
                passwordStatusIsError = false
            } catch {
                passwordStatus = error.localizedDescription
                passwordStatusIsError = true
            }
        }
    }

    private func forgetAdministratorPassword() {
        isSavingPassword = true
        Task {
            defer { isSavingPassword = false }
            do {
                try await portsManager.withOperationLog("Forget saved administrator password") {
                    try await portsManager.forgetAdministratorPassword()
                }
                administratorPassword = ""
                passwordStatus = "Saved password removed from the Keychain."
                passwordStatusIsError = false
            } catch {
                passwordStatus = error.localizedDescription
                passwordStatusIsError = true
            }
        }
    }
}
