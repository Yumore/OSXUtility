import Combine
import Foundation
import SwiftUI

@MainActor
final class MenuBarMonitoringSettings: ObservableObject {
    private static let enabledKey = "menuBarMonitoringEnabled"
    private static let metricsKey = "menuBarMonitoringMetrics"

    private let defaults: UserDefaults

    @Published var isEnabled: Bool {
        didSet { defaults.set(isEnabled, forKey: Self.enabledKey) }
    }

    @Published private(set) var enabledMetrics: Set<MenuBarMetric> {
        didSet { defaults.set(enabledMetrics.map(\.rawValue), forKey: Self.metricsKey) }
    }

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        defaults.register(defaults: [
            Self.enabledKey: true,
            Self.metricsKey: MenuBarMetric.allCases.map(\.rawValue)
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
