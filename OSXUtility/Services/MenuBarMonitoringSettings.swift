import Combine
import Foundation
import SwiftUI

private struct MenuBarSettingsDefaultsWriter: @unchecked Sendable {
    let defaults: UserDefaults

    func set(_ value: Any, forKey key: String) {
        defaults.set(value, forKey: key)
    }
}

@MainActor
final class MenuBarMonitoringSettings: ObservableObject {
    private static let enabledKey = "menuBarMonitoringEnabled"
    private static let metricsKey = "menuBarMonitoringMetrics"

    private let defaults: UserDefaults
    private let defaultsWriter: MenuBarSettingsDefaultsWriter
    private let persistenceQueue = DispatchQueue(label: "com.yumore.OSXUtility.menu-bar-settings", qos: .utility)

    @Published var isEnabled: Bool {
        didSet {
            let enabled = isEnabled
            let writer = defaultsWriter
            let key = Self.enabledKey
            persistenceQueue.async { writer.set(enabled, forKey: key) }
            OperationLogFile.shared.record("[设置] 菜单栏监控\(enabled ? "已启用" : "已停用")")
        }
    }

    @Published private(set) var enabledMetrics: Set<MenuBarMetric> {
        didSet {
            let metrics = enabledMetrics.map(\.rawValue)
            let writer = defaultsWriter
            let key = Self.metricsKey
            persistenceQueue.async { writer.set(metrics, forKey: key) }
            OperationLogFile.shared.record("[设置] 更新菜单栏监控项目：\(metrics.sorted().joined(separator: ", "))")
        }
    }

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        defaultsWriter = MenuBarSettingsDefaultsWriter(defaults: defaults)
        defaults.register(defaults: [
            Self.enabledKey: true,
            Self.metricsKey: MenuBarMetric.defaultMenuBarMetrics.map(\.rawValue)
        ])
        isEnabled = defaults.bool(forKey: Self.enabledKey)
        let savedMetrics = defaults.stringArray(forKey: Self.metricsKey) ?? []
        enabledMetrics = Set(savedMetrics.compactMap(MenuBarMetric.init(rawValue:)))
    }

    func isEnabled(_ metric: MenuBarMetric) -> Bool {
        enabledMetrics.contains(metric)
    }

    func setEnabled(_ enabled: Bool, for metric: MenuBarMetric) {
        if enabled {
            enabledMetrics.insert(metric)
        } else {
            enabledMetrics.remove(metric)
        }
    }

    func binding(for metric: MenuBarMetric) -> Binding<Bool> {
        Binding(
            get: { self.enabledMetrics.contains(metric) },
            set: { self.setEnabled($0, for: metric) }
        )
    }
}
