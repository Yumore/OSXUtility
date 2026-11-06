import AppKit
import Foundation

@MainActor
final class MenuBarAgentDelegate: NSObject, NSApplicationDelegate {
    private let monitor = MenuBarAgentMonitor()
    private var monitoringTask: Task<Void, Never>?
    private var statusItem: NSStatusItem?
    private var rightClickMonitor: Any?
    private let displayOrder: [MenuBarMetric] = [.cpu, .memory, .storage, .network, .gpu, .sensor, .fan]

    func applicationDidFinishLaunching(_ notification: Notification) {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        item.autosaveName = "com.yumore.OSXUtility.menu-bar-status"
        item.isVisible = false
        statusItem = item
        installRightClickMenuMonitor()

        monitoringTask = Task { [weak self] in
            guard let self else { return }
            await MenuBarAgentLog.shared.record("菜单栏监控服务已启动")
            await monitor.run { [weak self] configuration, snapshot in
                self?.render(configuration: configuration, snapshot: snapshot)
            }
        }
    }

    func applicationWillTerminate(_ notification: Notification) {
        monitoringTask?.cancel()
        if let rightClickMonitor {
            NSEvent.removeMonitor(rightClickMonitor)
            self.rightClickMonitor = nil
        }
        Task.detached(priority: .utility) {
            await MenuBarAgentLog.shared.record("菜单栏监控服务已停止")
        }
    }

    private func installRightClickMenuMonitor() {
        rightClickMonitor = NSEvent.addLocalMonitorForEvents(matching: .rightMouseDown) { [weak self] event in
            guard let self,
                  let button = self.statusItem?.button,
                  let window = button.window,
                  event.window === window,
                  button.bounds.contains(button.convert(event.locationInWindow, from: nil)) else {
                return event
            }

            NSMenu.popUpContextMenu(self.makeMenu(), with: event, for: button)
            return nil
        }
    }

    private func makeMenu() -> NSMenu {
        let menu = NSMenu()
        let openItem = NSMenuItem(title: "打开 OSXUtility", action: #selector(openMainApplication), keyEquivalent: "")
        openItem.target = self
        menu.addItem(openItem)
        menu.addItem(.separator())
        let quitItem = NSMenuItem(title: "退出 OSXUtility", action: #selector(quitApplication), keyEquivalent: "")
        quitItem.target = self
        menu.addItem(quitItem)
        return menu
    }

    private func render(
        configuration: MenuBarAgentMonitor.Configuration,
        snapshot: SystemMetricsSnapshot?
    ) {
        guard let statusItem else { return }
        let metrics = displayOrder.reversed().filter { configuration.metrics.contains($0) }
        let shouldShow = configuration.isEnabled && !metrics.isEmpty
        statusItem.isVisible = shouldShow
        guard shouldShow, let button = statusItem.button else { return }

        let title = metrics.map { metric in
            if metric == .network {
                return "↑\(Self.rate(snapshot?.networkUploadBytesPerSecond)) ↓\(Self.rate(snapshot?.networkDownloadBytesPerSecond))"
            }
            return "\(metric.abbreviation) \(snapshot?.value(for: metric) ?? "--")"
        }.joined(separator: "   ")
        button.attributedTitle = NSAttributedString(
            string: title,
            attributes: [
                .font: NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .medium),
                .foregroundColor: NSColor.labelColor
            ]
        )
        let accessibilityLabel = metrics.map { metric in
            "\(metric.title)：\(Self.title(for: metric, snapshot: snapshot))"
        }.joined(separator: "，")
        button.setAccessibilityLabel(accessibilityLabel)
    }

    private static func title(for metric: MenuBarMetric, snapshot: SystemMetricsSnapshot?) -> String {
        if metric == .network {
            return "↑\(rate(snapshot?.networkUploadBytesPerSecond)) ↓\(rate(snapshot?.networkDownloadBytesPerSecond))"
        }
        return snapshot?.value(for: metric) ?? "--"
    }

    private static func rate(_ bytesPerSecond: Double?) -> String {
        guard let bytesPerSecond else { return "--" }
        let kilobytes = max(0, bytesPerSecond) / 1_024
        if kilobytes >= 1_024 {
            return String(format: "%.1fM", kilobytes / 1_024)
        }
        return "\(Int(kilobytes.rounded()))K"
    }

    @objc private func openMainApplication() {
        Task.detached(priority: .utility) {
            let workspace = NSWorkspace.shared
            let installedApp = URL(fileURLWithPath: "/Applications/OSXUtility.app", isDirectory: true)
            let appURL = FileManager.default.fileExists(atPath: installedApp.path)
                ? installedApp
                : workspace.urlForApplication(withBundleIdentifier: "com.yumore.OSXUtility")
                    ?? installedApp
            let opened = workspace.open(appURL)
            await MenuBarAgentLog.shared.record(opened
                ? "已请求打开 OSXUtility"
                : "打开 OSXUtility 失败：\(appURL.path)")
        }
    }

    @objc private func quitApplication() {
        Task { @MainActor [weak self] in
            NSRunningApplication.runningApplications(withBundleIdentifier: "com.yumore.OSXUtility")
                .first(where: { $0.processIdentifier != ProcessInfo.processInfo.processIdentifier })?
                .terminate()

            let launchAgentURL = FileManager.default.homeDirectoryForCurrentUser
                .appendingPathComponent("Library/LaunchAgents/com.yumore.OSXUtility.MenuBarAgent.local.plist")
            if FileManager.default.fileExists(atPath: launchAgentURL.path) {
                let target = "gui/\(getuid())/com.yumore.OSXUtility.MenuBarAgent.local"
                let result = await Task.detached(priority: .utility) {
                    Self.runLaunchctl(["bootout", target])
                }.value
                guard result.code == 0 else {
                    await MenuBarAgentLog.shared.record("退出菜单栏监控失败：\(result.output)")
                    return
                }
                try? FileManager.default.removeItem(at: launchAgentURL)
            }

            await MenuBarAgentLog.shared.record("用户从菜单栏退出监控")
            NSApplication.shared.terminate(self)
        }
    }

    nonisolated private static func runLaunchctl(_ arguments: [String]) -> (code: Int32, output: String) {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/bin/launchctl")
        process.arguments = arguments
        let output = Pipe()
        process.standardOutput = output
        process.standardError = output
        do {
            try process.run()
            let data = output.fileHandleForReading.readDataToEndOfFile()
            process.waitUntilExit()
            return (process.terminationStatus, String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines))
        } catch {
            return (-1, error.localizedDescription)
        }
    }
}
