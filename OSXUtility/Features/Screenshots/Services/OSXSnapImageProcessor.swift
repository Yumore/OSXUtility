import AppKit
import CoreGraphics
import ImageIO
import UniformTypeIdentifiers
import Vision

struct OSXSnapImageProcessor {
    func readClipboardImageData() async -> Data? {
        await Task.detached(priority: .userInitiated) {
            NSPasteboard.general.data(forType: .png) ?? NSPasteboard.general.data(forType: .tiff)
        }.value
    }

    func writeClipboardImageData(_ data: Data) async -> Bool {
        await Task.detached(priority: .utility) {
            NSPasteboard.general.clearContents()
            return NSPasteboard.general.setData(data, forType: .png)
        }.value
    }

    func writeClipboardText(_ text: String) async -> Bool {
        await Task.detached(priority: .utility) {
            NSPasteboard.general.clearContents()
            return NSPasteboard.general.setString(text, forType: .string)
        }.value
    }

    func render(
        image: CGImage,
        selection: CGRect?,
        annotations: [OSXSnapAnnotation]
    ) async -> CGImage? {
        await Task.detached(priority: .userInitiated) {
            Self.renderSynchronously(image: image, selection: selection, annotations: annotations)
        }.value
    }

    func pngData(from image: CGImage) async throws -> Data {
        try await Task.detached(priority: .utility) {
            let output = NSMutableData()
            guard let destination = CGImageDestinationCreateWithData(output, UTType.png.identifier as CFString, 1, nil) else {
                throw ImageError.pngEncodingFailed
            }
            CGImageDestinationAddImage(destination, image, nil)
            guard CGImageDestinationFinalize(destination) else {
                throw ImageError.pngEncodingFailed
            }
            return output as Data
        }.value
    }

    func decodeImage(data: Data) async throws -> CGImage {
        try await Task.detached(priority: .utility) {
            guard let source = CGImageSourceCreateWithData(data as CFData, nil),
                  let image = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
                throw ImageError.imageDecodeFailed
            }
            return image
        }.value
    }

    func recognizeText(in image: CGImage) async throws -> String {
        try await Task.detached(priority: .userInitiated) {
            let request = VNRecognizeTextRequest()
            request.recognitionLevel = .accurate
            request.usesLanguageCorrection = true
            try VNImageRequestHandler(cgImage: image).perform([request])
            return (request.results ?? []).compactMap { $0.topCandidates(1).first?.string }.joined(separator: "\n")
        }.value
    }

    func writePNG(_ data: Data, to url: URL) async throws {
        try await Task.detached(priority: .utility) {
            try data.write(to: url, options: .atomic)
        }.value
    }

    private static func renderSynchronously(
        image: CGImage,
        selection: CGRect?,
        annotations: [OSXSnapAnnotation]
    ) -> CGImage? {
        let imageBounds = CGRect(x: 0, y: 0, width: image.width, height: image.height)
        let requestedCrop: CGRect
        if let selection {
            requestedCrop = CGRect(
                x: selection.minX * CGFloat(image.width),
                y: selection.minY * CGFloat(image.height),
                width: selection.width * CGFloat(image.width),
                height: selection.height * CGFloat(image.height)
            ).integral.intersection(imageBounds)
        } else {
            requestedCrop = imageBounds
        }
        guard requestedCrop.width >= 1,
              requestedCrop.height >= 1,
              let cropped = image.cropping(to: requestedCrop) else {
            return nil
        }
        let width = cropped.width
        let height = cropped.height
        guard let context = CGContext(
            data: nil,
            width: width,
            height: height,
            bitsPerComponent: 8,
            bytesPerRow: 0,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ) else {
            return cropped
        }
        context.interpolationQuality = .high
        context.translateBy(x: 0, y: CGFloat(height))
        context.scaleBy(x: 1, y: -1)
        context.draw(cropped, in: CGRect(x: 0, y: 0, width: width, height: height))

        for annotation in annotations {
            let points = annotation.points.map {
                CGPoint(
                    x: $0.x * CGFloat(image.width) - requestedCrop.minX,
                    y: $0.y * CGFloat(image.height) - requestedCrop.minY
                )
            }
            guard let path = path(for: annotation.kind, points: points) else { continue }
            context.addPath(path)
            context.setStrokeColor(CGColor(
                red: CGFloat(annotation.ink.red),
                green: CGFloat(annotation.ink.green),
                blue: CGFloat(annotation.ink.blue),
                alpha: 1
            ))
            context.setLineWidth(annotation.lineWidth)
            context.setLineCap(.round)
            context.setLineJoin(.round)
            context.strokePath()
        }
        return context.makeImage()
    }

    private static func path(for kind: OSXSnapAnnotation.Kind, points: [CGPoint]) -> CGPath? {
        guard let first = points.first else { return nil }
        let path = CGMutablePath()
        switch kind {
        case .pen:
            guard points.count > 1 else { return nil }
            path.move(to: first)
            points.dropFirst().forEach { path.addLine(to: $0) }
        case .rectangle, .ellipse:
            guard let last = points.last else { return nil }
            let rect = CGRect(x: first.x, y: first.y, width: last.x - first.x, height: last.y - first.y).standardized
            if kind == .rectangle { path.addRect(rect) } else { path.addEllipse(in: rect) }
        case .line:
            guard let last = points.last else { return nil }
            path.move(to: first)
            path.addLine(to: last)
        case .arrow:
            guard let last = points.last else { return nil }
            path.move(to: first)
            path.addLine(to: last)
            let angle = atan2(last.y - first.y, last.x - first.x)
            let headLength: CGFloat = 14
            let left = CGPoint(x: last.x - headLength * cos(angle - .pi / 6), y: last.y - headLength * sin(angle - .pi / 6))
            let right = CGPoint(x: last.x - headLength * cos(angle + .pi / 6), y: last.y - headLength * sin(angle + .pi / 6))
            path.move(to: left)
            path.addLine(to: last)
            path.addLine(to: right)
        }
        return path
    }

    enum ImageError: LocalizedError {
        case pngEncodingFailed
        case imageDecodeFailed

        var errorDescription: String? {
            switch self {
            case .pngEncodingFailed: return "The capture could not be encoded as PNG."
            case .imageDecodeFailed: return "The clipboard does not contain a readable image."
            }
        }
    }
}
