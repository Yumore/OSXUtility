import AppKit
import Combine
import SwiftUI

@MainActor
final class BeagleXDesktopOverlayManager: ObservableObject {
    @Published var isEnabled = UserDefaults.standard.bool(forKey: "BeagleX.desktopOverlayEnabled") {
        didSet {
            let enabled = isEnabled
            persistenceQueue.async {
                UserDefaults.standard.set(enabled, forKey: "BeagleX.desktopOverlayEnabled")
            }
            OperationLogFile.shared.record("[设置] 桌面性能浮窗\(enabled ? "已启用" : "已停用")")
            updatePanelVisibility()
        }
    }

    private let persistenceQueue = DispatchQueue(label: "com.yumore.OSXUtility.desktop-overlay-settings", qos: .utility)
    private weak var metricsMonitor: SystemMetricsMonitor?
    private var panel: NSPanel?

    func configure(metricsMonitor: SystemMetricsMonitor) {
        self.metricsMonitor = metricsMonitor
        updatePanelVisibility()
    }

    private func updatePanelVisibility() {
        guard isEnabled else {
            panel?.close()
            panel = nil
            return
        }
        guard let metricsMonitor else { return }
        if let panel {
            panel.orderFrontRegardless()
            return
        }

        let panel = NSPanel(
            contentRect: NSRect(x: 0, y: 0, width: 300, height: 78),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )
        panel.isFloatingPanel = true
        panel.level = .floating
        panel.collectionBehavior = [.canJoinAllSpaces, .stationary, .ignoresCycle]
        panel.hidesOnDeactivate = false
        panel.isReleasedWhenClosed = false
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.ignoresMouseEvents = true
        panel.contentView = NSHostingView(rootView: BeagleXDesktopOverlayView().environmentObject(metricsMonitor))
        if let screen = NSScreen.main?.visibleFrame {
            let margin: CGFloat = 24
            panel.setFrameOrigin(NSPoint(x: screen.maxX - panel.frame.width - margin, y: screen.maxY - panel.frame.height - margin))
        }
        self.panel = panel
        panel.orderFrontRegardless()
    }
}
