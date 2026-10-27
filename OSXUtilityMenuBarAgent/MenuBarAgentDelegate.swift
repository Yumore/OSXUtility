import AppKit
import Foundation

@MainActor
final class MenuBarAgentDelegate: NSObject, NSApplicationDelegate {
    private let monitor = MenuBarAgentMonitor()
    private var monitoringTask: Task<Void, Never>?
    private var statusItem: NSStatusItem?

    func applicationDidFinishLaunching(_ notification: Notification) {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        item.menu = makeMenu()
        statusItem = item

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
        let shouldShow = configuration.isEnabled && !configuration.metrics.isEmpty
        statusItem?.isVisible = shouldShow
        guard shouldShow, let button = statusItem?.button else { return }

        let order: [MenuBarMetric] = [.cpu, .memory, .storage, .network, .gpu, .sensor, .fan]
        let labels = order.compactMap { metric -> String? in
            guard configuration.metrics.contains(metric) else { return nil }
            if metric == .network {
                return "↑\(Self.rate(snapshot?.networkUploadBytesPerSecond)) ↓\(Self.rate(snapshot?.networkDownloadBytesPerSecond))"
            }
            return "\(metric.abbreviation) \(snapshot?.value(for: metric) ?? "--")"
        }
        button.attributedTitle = NSAttributedString(
            string: labels.joined(separator: "  │  "),
            attributes: [
                .font: NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .medium),
                .foregroundColor: NSColor.labelColor
            ]
        )
        button.setAccessibilityLabel("系统状态：\(labels.joined(separator: "，"))")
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
        let appURL = Bundle.main.bundleURL
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
        Task.detached(priority: .utility) {
            let opened = NSWorkspace.shared.open(appURL)
            await MenuBarAgentLog.shared.record(opened
                ? "已请求打开 OSXUtility"
                : "打开 OSXUtility 失败：\(appURL.path)")
        }
    }
}
