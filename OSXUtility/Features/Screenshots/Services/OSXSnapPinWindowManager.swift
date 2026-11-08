import AppKit
import Combine
import SwiftUI

@MainActor
final class OSXSnapPinWindowManager: NSObject, ObservableObject, NSWindowDelegate {
    static let shared = OSXSnapPinWindowManager()

    private var windows: [NSPanel] = []

    func pin(_ image: CGImage) {
        let imageSize = NSSize(width: image.width, height: image.height)
        let scale = min(1, 520 / max(imageSize.width, imageSize.height))
        let size = NSSize(width: max(240, imageSize.width * scale), height: max(160, imageSize.height * scale))
        let panel = NSPanel(
            contentRect: NSRect(origin: .zero, size: size),
            styleMask: [.titled, .closable, .resizable, .utilityWindow],
            backing: .buffered,
            defer: false
        )
        panel.title = "OSXSnap Pin"
        panel.isFloatingPanel = true
        panel.level = .floating
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        panel.hidesOnDeactivate = false
        panel.isReleasedWhenClosed = false
        panel.contentView = NSHostingView(rootView: OSXSnapPinnedImageView(image: image))
        panel.delegate = self
        panel.center()
        windows.append(panel)
        panel.orderFrontRegardless()
    }

    func windowWillClose(_ notification: Notification) {
        guard let panel = notification.object as? NSPanel else { return }
        windows.removeAll { $0 === panel }
    }
}

private struct OSXSnapPinnedImageView: View {
    let image: CGImage

    var body: some View {
        Image(decorative: image, scale: 1)
            .resizable()
            .interpolation(.high)
            .scaledToFit()
            .frame(minWidth: 200, minHeight: 120)
            .padding(8)
            .background(Color.black)
    }
}
