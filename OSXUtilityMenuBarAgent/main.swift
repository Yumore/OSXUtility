import AppKit

MainActor.assumeIsolated {
    let application = NSApplication.shared
    let delegate = MenuBarAgentDelegate()
    application.delegate = delegate
    application.setActivationPolicy(.accessory)
    application.run()
}
