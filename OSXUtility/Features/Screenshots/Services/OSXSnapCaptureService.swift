import CoreGraphics
import Foundation
import ScreenCaptureKit

struct OSXSnapDisplay: Hashable, Identifiable, Sendable {
    let id: UInt32
    let name: String
    let width: Int
    let height: Int
}

struct OSXSnapCaptureService {
    func displays() async throws -> [OSXSnapDisplay] {
        let content = try await SCShareableContent.current
        return content.displays.enumerated().map { index, display in
            OSXSnapDisplay(
                id: display.displayID,
                name: "Display \(index + 1) · \(display.width) × \(display.height)",
                width: display.width,
                height: display.height
            )
        }
    }

    func captureDisplay(id: UInt32) async throws -> CGImage {
        let content = try await SCShareableContent.current
        guard let display = content.displays.first(where: { $0.displayID == id }) else {
            throw CaptureError.displayUnavailable
        }

        let appWindows = content.windows.filter {
            $0.owningApplication?.bundleIdentifier == Bundle.main.bundleIdentifier
        }
        let filter = SCContentFilter(display: display, excludingWindows: appWindows)
        let configuration = SCStreamConfiguration()
        configuration.width = max(1, Int(CGDisplayPixelsWide(id)))
        configuration.height = max(1, Int(CGDisplayPixelsHigh(id)))
        configuration.captureResolution = .best
        configuration.showsCursor = false

        return try await withCheckedThrowingContinuation { continuation in
            SCScreenshotManager.captureImage(contentFilter: filter, configuration: configuration) { image, error in
                if let image {
                    continuation.resume(returning: image)
                } else if let error {
                    continuation.resume(throwing: error)
                } else {
                    continuation.resume(throwing: CaptureError.emptyCapture)
                }
            }
        }
    }

    enum CaptureError: LocalizedError {
        case displayUnavailable
        case emptyCapture

        var errorDescription: String? {
            switch self {
            case .displayUnavailable:
                return "The selected display is no longer available. Refresh the display list and try again."
            case .emptyCapture:
                return "ScreenCaptureKit did not return an image. Check Screen Recording permission and try again."
            }
        }
    }
}
