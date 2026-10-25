import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct OSXSnapView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @State private var displays: [OSXSnapDisplay] = []
    @State private var selectedDisplayID: UInt32?
    @State private var capturedImage: CGImage?
    @State private var selection: CGRect?
    @State private var annotations: [OSXSnapAnnotation] = []
    @State private var undoStack: [[OSXSnapAnnotation]] = []
    @State private var redoStack: [[OSXSnapAnnotation]] = []
    @State private var tool: CanvasTool = .select
    @State private var inkIndex = 0
    @State private var lineWidth = 4.0
    @State private var recognizedText = ""
    @State private var isWorking = false
    @State private var errorMessage: String?

    private let captureService = OSXSnapCaptureService()
    private let imageProcessor = OSXSnapImageProcessor()

    fileprivate enum CanvasTool: String, CaseIterable, Identifiable {
        case select = "Select"
        case pen = "Pen"
        case rectangle = "Rectangle"
        case ellipse = "Ellipse"
        case line = "Line"
        case arrow = "Arrow"

        var id: Self { self }

        var annotationKind: OSXSnapAnnotation.Kind? {
            switch self {
            case .select: return nil
            case .pen: return .pen
            case .rectangle: return .rectangle
            case .ellipse: return .ellipse
            case .line: return .line
            case .arrow: return .arrow
            }
        }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                header
                captureControls

                if let capturedImage {
                    canvasToolbar
                    OSXSnapCanvas(
                        image: capturedImage,
                        selection: $selection,
                        annotations: $annotations,
                        undoStack: $undoStack,
                        redoStack: $redoStack,
                        tool: tool,
                        ink: OSXSnapAnnotation.Ink.palette[inkIndex],
                        lineWidth: lineWidth
                    )
                    .frame(height: min(CGFloat(620), max(CGFloat(300), CGFloat(capturedImage.height) * min(1, CGFloat(900) / CGFloat(capturedImage.width)))))
                    .background(Color.black, in: RoundedRectangle(cornerRadius: 14))

                    imageActions

                    if !recognizedText.isEmpty {
                        VStack(alignment: .leading, spacing: 8) {
                            HStack {
                                Text("Recognized Text").font(.headline)
                                Spacer()
                                Button("Copy Text") { copyTextToClipboard() }
                                    .buttonStyle(.themeSecondary)
                            }
                            TextEditor(text: $recognizedText)
                                .font(.system(.body, design: .monospaced))
                                .frame(minHeight: 100, maxHeight: 220)
                                .scrollContentBackground(.hidden)
                        }
                        .padding(14)
                        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 12))
                    }
                } else {
                    emptyState
                }
            }
            .frame(maxWidth: 1100, alignment: .leading)
            .padding(24)
            .frame(maxWidth: .infinity, alignment: .top)
        }
        .background(Color.surfacePrimary)
        .navigationTitle("OSXSnap")
        .alert("OSXSnap", isPresented: Binding(
            get: { errorMessage != nil },
            set: { if !$0 { errorMessage = nil } }
        )) {
            Button("OK", role: .cancel) { errorMessage = nil }
        } message: {
            Text(errorMessage ?? "")
        }
    }

    private var header: some View {
        HStack(spacing: 14) {
            Image(systemName: "viewfinder")
                .font(.system(size: 30))
                .foregroundStyle(Color.brandPrimary)
                .frame(width: 56, height: 56)
                .background(Color.brandPrimary.opacity(0.12), in: RoundedRectangle(cornerRadius: 14))
            VStack(alignment: .leading, spacing: 4) {
                Text("OSXSnap").font(.largeTitle.bold()).foregroundStyle(Color.textPrimary)
                Text("Capture, crop, annotate, pin, and recognize text locally.")
                    .font(.subheadline).foregroundStyle(Color.textSecondary)
            }
            Spacer()
            if isWorking { ProgressView().controlSize(.small) }
        }
    }

    private var captureControls: some View {
        HStack(spacing: 10) {
            if displays.isEmpty {
                Text("Display list loads when requested")
                    .font(.caption).foregroundStyle(Color.textSecondary)
                    .frame(width: 220, alignment: .leading)
            } else {
                Picker("Display", selection: $selectedDisplayID) {
                    ForEach(displays) { display in
                        Text(display.name).tag(Optional(display.id))
                    }
                }
                .frame(maxWidth: 300)
                .disabled(isWorking)
            }

            Button { Task { await refreshDisplays() } } label: {
                Label("Displays", systemImage: "arrow.clockwise")
            }
            .buttonStyle(.themeSecondary)
            .disabled(isWorking)

            Button { Task { await captureDisplay() } } label: {
                if isWorking { ProgressView().controlSize(.small); Text("Working…") }
                else { Label("Capture Display", systemImage: "camera") }
            }
            .buttonStyle(.themePrimary)
            .disabled(isWorking)

            Button { Task { await loadClipboardImage() } } label: {
                Label("Load Clipboard Image", systemImage: "clipboard")
            }
            .buttonStyle(.themeSecondary)
            .disabled(isWorking)
            Spacer()
        }
    }

    private var canvasToolbar: some View {
        HStack(spacing: 12) {
            Picker("Tool", selection: $tool) {
                ForEach(CanvasTool.allCases) { item in Text(item.rawValue).tag(item) }
            }
            .pickerStyle(.segmented)
            .frame(maxWidth: 520)
            .disabled(isWorking)

            if tool.annotationKind != nil {
                HStack(spacing: 6) {
                    ForEach(Array(OSXSnapAnnotation.Ink.palette.enumerated()), id: \.offset) { index, ink in
                        Circle()
                            .fill(Color(red: ink.red, green: ink.green, blue: ink.blue))
                            .frame(width: 18, height: 18)
                            .overlay(Circle().stroke(Color.textSecondary.opacity(0.5), lineWidth: 1))
                            .padding(2)
                            .background(inkIndex == index ? Color.brandPrimary.opacity(0.2) : .clear, in: Circle())
                            .contentShape(Circle())
                            .onTapGesture { inkIndex = index }
                    }
                }
            }
            if tool.annotationKind != nil {
                Picker("Stroke", selection: $lineWidth) {
                    Text("Thin").tag(2.0)
                    Text("Medium").tag(4.0)
                    Text("Thick").tag(7.0)
                }
                .frame(width: 110)
            }
            Spacer(minLength: 4)
            Button { undoAnnotation() } label: {
                Label("Undo", systemImage: "arrow.uturn.backward")
            }
            .buttonStyle(.themeSecondary)
            .disabled(undoStack.isEmpty || isWorking)
            Button { redoAnnotation() } label: {
                Label("Redo", systemImage: "arrow.uturn.forward")
            }
            .buttonStyle(.themeSecondary)
            .disabled(redoStack.isEmpty || isWorking)
            Button("Clear Marks") { clearAnnotations() }
                .buttonStyle(.themeSecondary)
                .disabled(annotations.isEmpty || isWorking)
        }
        .padding(12)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 12))
    }

    private var imageActions: some View {
        HStack(spacing: 10) {
            Text(selection == nil ? "Whole image selected" : "Region selected")
                .font(.caption).foregroundStyle(Color.textSecondary)
            if selection != nil {
                Button("Select Full Image") {
                    selection = nil
                    portsManager.appendConsoleLog("[OSXSnap] Selected the full captured image.")
                }
                    .buttonStyle(.themeSecondary)
                    .disabled(isWorking)
            }
            Spacer()
            Button { Task { await copyImage() } } label: { Label("Copy", systemImage: "doc.on.doc") }
                .buttonStyle(.themeSecondary)
                .disabled(isWorking)
            Button { beginSaveImage() } label: { Label("Save…", systemImage: "square.and.arrow.down") }
                .buttonStyle(.themeSecondary)
                .disabled(isWorking)
            Button { Task { await pinImage() } } label: { Label("Pin", systemImage: "pin.fill") }
                .buttonStyle(.themePrimary)
                .disabled(isWorking)
            Button { Task { await recognizeText() } } label: { Label("OCR", systemImage: "text.viewfinder") }
                .buttonStyle(.themeSecondary)
                .disabled(isWorking)
        }
    }

    private var emptyState: some View {
        VStack(alignment: .leading, spacing: 10) {
            Label("Ready to capture", systemImage: "viewfinder")
                .font(.headline).foregroundStyle(Color.textPrimary)
            Text("Choose a display and capture it, or load an image from the clipboard. Drag on the preview to select a region; use the toolbar to annotate, copy, save, pin, or run on-device OCR.")
                .font(.subheadline).foregroundStyle(Color.textSecondary)
            Text("First capture requires Screen Recording permission in System Settings → Privacy & Security.")
                .font(.caption).foregroundStyle(Color.textTertiary)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(20)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private func refreshDisplays() async {
        guard !isWorking else { return }
        isWorking = true
        defer { isWorking = false }
        do {
            displays = try await portsManager.withOperationLog("OSXSnap list available displays") {
                try await captureService.displays()
            }
            if !displays.contains(where: { $0.id == selectedDisplayID }) {
                selectedDisplayID = displays.first?.id
            }
            if displays.isEmpty { errorMessage = "No display is currently available for capture." }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func captureDisplay() async {
        guard !isWorking else { return }
        isWorking = true
        defer { isWorking = false }
        do {
            if displays.isEmpty {
                displays = try await portsManager.withOperationLog("OSXSnap list available displays") {
                    try await captureService.displays()
                }
            }
            guard let displayID = selectedDisplayID.flatMap({ selectedID in displays.first(where: { $0.id == selectedID })?.id })
                    ?? displays.first?.id else {
                throw OSXSnapCaptureService.CaptureError.displayUnavailable
            }
            selectedDisplayID = displayID
            let image = try await portsManager.withOperationLog("OSXSnap capture display \(displayID)") {
                try await captureService.captureDisplay(id: displayID)
            }
            capturedImage = image
            selection = nil
            resetCanvas()
            recognizedText = ""
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func loadClipboardImage() async {
        guard !isWorking else { return }
        isWorking = true
        defer { isWorking = false }
        do {
            let image = try await portsManager.withOperationLog("OSXSnap load image from clipboard") {
                guard let data = NSPasteboard.general.data(forType: .png) ?? NSPasteboard.general.data(forType: .tiff) else {
                    throw OSXSnapError.clipboardImageUnavailable
                }
                return try await imageProcessor.decodeImage(data: data)
            }
            capturedImage = image
            selection = nil
            resetCanvas()
            recognizedText = ""
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func copyImage() async {
        guard !isWorking else { return }
        isWorking = true
        defer { isWorking = false }
        do {
            try await portsManager.withOperationLog("OSXSnap copy selected image to clipboard") {
                let image = try await outputImage()
                let data = try await imageProcessor.pngData(from: image)
                NSPasteboard.general.clearContents()
                guard NSPasteboard.general.setData(data, forType: .png) else {
                    throw OSXSnapError.clipboardWriteFailed
                }
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func beginSaveImage() {
        portsManager.appendConsoleLog("[OSXSnap] Opened the PNG save dialog.")
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.png]
        panel.nameFieldStringValue = "OSXSnap-\(Int(Date().timeIntervalSince1970)).png"
        panel.begin { response in
            guard response == .OK, let url = panel.url else {
                portsManager.appendConsoleLog("[OSXSnap] PNG export cancelled by user.")
                return
            }
            Task { await saveImage(to: url) }
        }
    }

    private func saveImage(to url: URL) async {
        guard !isWorking else { return }
        isWorking = true
        defer { isWorking = false }
        do {
            try await portsManager.withOperationLog("OSXSnap save image to \(url.path)") {
                let image = try await outputImage()
                let data = try await imageProcessor.pngData(from: image)
                try await imageProcessor.writePNG(data, to: url)
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func pinImage() async {
        guard !isWorking else { return }
        isWorking = true
        defer { isWorking = false }
        do {
            try await portsManager.withOperationLog("OSXSnap pin selected image") {
                let image = try await outputImage()
                OSXSnapPinWindowManager.shared.pin(image)
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func recognizeText() async {
        guard !isWorking else { return }
        isWorking = true
        defer { isWorking = false }
        do {
            let result = try await portsManager.withOperationLog("OSXSnap recognize text with Vision") {
                let image = try await outputImage()
                let recognizedText = try await imageProcessor.recognizeText(in: image)
                if !recognizedText.isEmpty {
                    NSPasteboard.general.clearContents()
                    guard NSPasteboard.general.setString(recognizedText, forType: .string) else {
                        throw OSXSnapError.clipboardWriteFailed
                    }
                }
                return recognizedText
            }
            recognizedText = result
            if result.isEmpty { portsManager.appendConsoleLog("[OSXSnap] OCR completed with no recognized text.") }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func outputImage() async throws -> CGImage {
        guard let capturedImage,
              let output = await imageProcessor.render(image: capturedImage, selection: selection, annotations: annotations) else {
            throw OSXSnapError.imageUnavailable
        }
        return output
    }

    private func copyTextToClipboard() {
        guard !recognizedText.isEmpty else { return }
        let text = recognizedText
        Task {
            do {
                try await portsManager.withOperationLog("OSXSnap copy recognized text to clipboard") {
                    NSPasteboard.general.clearContents()
                    guard NSPasteboard.general.setString(text, forType: .string) else {
                        throw OSXSnapError.clipboardWriteFailed
                    }
                }
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }

    private func undoAnnotation() {
        guard let previous = undoStack.popLast() else { return }
        redoStack.append(annotations)
        annotations = previous
        portsManager.appendConsoleLog("[OSXSnap] Undid the last annotation change.")
    }

    private func redoAnnotation() {
        guard let next = redoStack.popLast() else { return }
        undoStack.append(annotations)
        annotations = next
        portsManager.appendConsoleLog("[OSXSnap] Redid the last annotation change.")
    }

    private func clearAnnotations() {
        guard !annotations.isEmpty else { return }
        undoStack.append(annotations)
        redoStack.removeAll()
        let count = annotations.count
        annotations.removeAll()
        portsManager.appendConsoleLog("[OSXSnap] Cleared \(count) annotation(s).")
    }

    private func resetCanvas() {
        annotations.removeAll()
        undoStack.removeAll()
        redoStack.removeAll()
    }

    private enum OSXSnapError: LocalizedError {
        case imageUnavailable
        case clipboardImageUnavailable
        case clipboardWriteFailed

        var errorDescription: String? {
            switch self {
            case .imageUnavailable:
                return "There is no valid image region to process. Select another area and try again."
            case .clipboardImageUnavailable:
                return "The clipboard does not contain a PNG or TIFF image."
            case .clipboardWriteFailed:
                return "The image or text could not be written to the clipboard."
            }
        }
    }
}

private struct OSXSnapCanvas: View {
    @EnvironmentObject private var portsManager: PortsManager
    let image: CGImage
    @Binding var selection: CGRect?
    @Binding var annotations: [OSXSnapAnnotation]
    @Binding var undoStack: [[OSXSnapAnnotation]]
    @Binding var redoStack: [[OSXSnapAnnotation]]
    let tool: OSXSnapView.CanvasTool
    let ink: OSXSnapAnnotation.Ink
    let lineWidth: Double
    @State private var dragStart: CGPoint?
    @State private var draft: OSXSnapAnnotation?

    var body: some View {
        GeometryReader { proxy in
            let imageRect = aspectFitRect(imageSize: CGSize(width: image.width, height: image.height), in: proxy.size)
            ZStack {
                Image(decorative: image, scale: 1)
                    .resizable()
                    .interpolation(.high)
                    .scaledToFit()
                    .frame(width: proxy.size.width, height: proxy.size.height)
                Canvas { context, _ in
                    if let selection {
                        let rect = viewRect(for: selection, in: imageRect)
                        context.fill(Path(rect), with: .color(Color.brandPrimary.opacity(0.15)))
                        context.stroke(Path(rect), with: .color(Color.brandPrimary), lineWidth: 2)
                    }
                    for annotation in annotations + (draft.map { [$0] } ?? []) {
                        draw(annotation, in: &context, imageRect: imageRect)
                    }
                }
                Rectangle()
                    .fill(.clear)
                    .contentShape(Rectangle())
                    .gesture(dragGesture(imageRect: imageRect))
                    .onHover { inside in
                        guard inside else { return }
                        (tool == .select ? NSCursor.crosshair : NSCursor.arrow).set()
                    }
            }
            .frame(width: proxy.size.width, height: proxy.size.height)
            .clipShape(RoundedRectangle(cornerRadius: 14))
        }
    }

    private func dragGesture(imageRect: CGRect) -> some Gesture {
        DragGesture(minimumDistance: 1)
            .onChanged { value in
                let current = normalizedPoint(value.location, in: imageRect)
                if dragStart == nil { dragStart = current }
                guard let dragStart else { return }
                switch tool {
                case .select:
                    selection = normalizedRect(from: dragStart, to: current)
                case .pen:
                    if var draft, draft.kind == .pen {
                        if draft.points.last.map({ hypot($0.x - current.x, $0.y - current.y) > 0.001 }) ?? true {
                            draft.points.append(current)
                        }
                        self.draft = draft
                    } else {
                        draft = makeAnnotation(kind: .pen, points: [dragStart, current], imageRect: imageRect)
                    }
                case .rectangle, .ellipse, .line, .arrow:
                    self.draft = makeAnnotation(kind: tool.annotationKind!, points: [dragStart, current], imageRect: imageRect)
                }
            }
            .onEnded { value in
                if tool != .select, let draft {
                    undoStack.append(annotations)
                    annotations.append(draft)
                    redoStack.removeAll()
                    portsManager.appendConsoleLog("[OSXSnap] Added \(draft.kind.rawValue.lowercased()) annotation.")
                }
                if tool == .select, let dragStart {
                    let region = normalizedRect(from: dragStart, to: normalizedPoint(value.location, in: imageRect))
                    selection = region
                    portsManager.appendConsoleLog("[OSXSnap] Selected image region \(Int(region.width * 100))% × \(Int(region.height * 100))%.")
                }
                dragStart = nil
                draft = nil
            }
    }

    private func makeAnnotation(kind: OSXSnapAnnotation.Kind, points: [CGPoint], imageRect: CGRect) -> OSXSnapAnnotation {
        OSXSnapAnnotation(
            kind: kind,
            points: points,
            ink: ink,
            lineWidth: CGFloat(lineWidth * Double(image.width) / max(1, Double(imageRect.width)))
        )
    }

    private func draw(_ annotation: OSXSnapAnnotation, in context: inout GraphicsContext, imageRect: CGRect) {
        guard let first = annotation.points.first else { return }
        let points = annotation.points.map { CGPoint(x: imageRect.minX + $0.x * imageRect.width, y: imageRect.minY + $0.y * imageRect.height) }
        var path = Path()
        switch annotation.kind {
        case .pen:
            path.addLines(points)
        case .rectangle, .ellipse:
            guard let last = points.last else { return }
            let rect = CGRect(x: first.x, y: first.y, width: last.x - first.x, height: last.y - first.y).standardized
            if annotation.kind == .rectangle { path.addRect(rect) } else { path.addEllipse(in: rect) }
        case .line:
            guard let last = points.last else { return }
            path.move(to: first)
            path.addLine(to: last)
        case .arrow:
            guard let last = points.last else { return }
            path.move(to: first)
            path.addLine(to: last)
            let angle = atan2(last.y - first.y, last.x - first.x)
            let size: CGFloat = 12
            path.move(to: CGPoint(x: last.x - size * cos(angle - .pi / 6), y: last.y - size * sin(angle - .pi / 6)))
            path.addLine(to: last)
            path.addLine(to: CGPoint(x: last.x - size * cos(angle + .pi / 6), y: last.y - size * sin(angle + .pi / 6)))
        }
        let color = Color(red: annotation.ink.red, green: annotation.ink.green, blue: annotation.ink.blue)
        context.stroke(path, with: .color(color), style: StrokeStyle(lineWidth: max(1, annotation.lineWidth * imageRect.width / CGFloat(image.width)), lineCap: .round, lineJoin: .round))
    }

    private func normalizedPoint(_ point: CGPoint, in rect: CGRect) -> CGPoint {
        CGPoint(
            x: min(1, max(0, (point.x - rect.minX) / max(1, rect.width))),
            y: min(1, max(0, (point.y - rect.minY) / max(1, rect.height)))
        )
    }

    private func normalizedRect(from start: CGPoint, to end: CGPoint) -> CGRect {
        CGRect(x: start.x, y: start.y, width: end.x - start.x, height: end.y - start.y).standardized
    }

    private func viewRect(for normalizedRect: CGRect, in rect: CGRect) -> CGRect {
        CGRect(
            x: rect.minX + normalizedRect.minX * rect.width,
            y: rect.minY + normalizedRect.minY * rect.height,
            width: normalizedRect.width * rect.width,
            height: normalizedRect.height * rect.height
        )
    }

    private func aspectFitRect(imageSize: CGSize, in container: CGSize) -> CGRect {
        guard imageSize.width > 0, imageSize.height > 0, container.width > 0, container.height > 0 else { return .zero }
        let scale = min(container.width / imageSize.width, container.height / imageSize.height)
        let size = CGSize(width: imageSize.width * scale, height: imageSize.height * scale)
        return CGRect(x: (container.width - size.width) / 2, y: (container.height - size.height) / 2, width: size.width, height: size.height)
    }
}
