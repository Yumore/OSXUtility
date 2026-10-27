import AppKit
import Foundation

@MainActor
final class MenuBarAgentDelegate: NSObject, NSApplicationDelegate {
    private let monitor = MenuBarAgentMonitor()
    private var monitoringTask: Task<Void, Never>?
    private var statusItems: [MenuBarMetric: NSStatusItem] = [:]
    private let displayOrder: [MenuBarMetric] = [.cpu, .memory, .storage, .network, .gpu, .sensor, .fan]

    func applicationDidFinishLaunching(_ notification: Notification) {
        for metric in displayOrder.reversed() {
            let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
            item.menu = makeMenu()
            item.isVisible = false
            statusItems[metric] = item
        }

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
        Task.detached(priority: .utility) {
            await MenuBarAgentLog.shared.record("菜单栏监控服务已停止")
        }
    }

    private func makeMenu() -> NSMenu {
        let menu = NSMenu()
        let openItem = NSMenuItem(title: "打开 OSXUtility", action: #selector(openMainApplication), keyEquivalent: "")
        openItem.target = self
        menu.addItem(openItem)
        return menu
    }

    private func render(
        configuration: MenuBarAgentMonitor.Configuration,
        snapshot: SystemMetricsSnapshot?
    ) {
        for metric in displayOrder {
            guard let item = statusItems[metric] else { continue }
            let shouldShow = configuration.isEnabled && configuration.metrics.contains(metric)
            item.isVisible = shouldShow
            guard shouldShow, let button = item.button else { continue }
            let title: String
            if metric == .network {
                title = "↑\(Self.rate(snapshot?.networkUploadBytesPerSecond)) ↓\(Self.rate(snapshot?.networkDownloadBytesPerSecond))"
            } else {
                title = "\(metric.abbreviation) \(snapshot?.value(for: metric) ?? "--")"
            }
            button.attributedTitle = NSAttributedString(
                string: title,
                attributes: [
                    .font: NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .medium),
                    .foregroundColor: NSColor.labelColor
                ]
            )
            button.setAccessibilityLabel("\(metric.title)：\(title)")
        }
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
}
