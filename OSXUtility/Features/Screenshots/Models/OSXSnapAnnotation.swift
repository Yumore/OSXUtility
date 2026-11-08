import Foundation

struct OSXSnapAnnotation: Identifiable, Sendable {
    enum Kind: String, CaseIterable, Identifiable, Sendable {
        case pen = "Pen"
        case rectangle = "Rectangle"
        case ellipse = "Ellipse"
        case line = "Line"
        case arrow = "Arrow"

        var id: Self { self }
    }

    struct Ink: Sendable {
        let red: Double
        let green: Double
        let blue: Double

        static let palette: [Ink] = [
            Ink(red: 1, green: 0.22, blue: 0.20),
            Ink(red: 1, green: 0.62, blue: 0.05),
            Ink(red: 1, green: 0.86, blue: 0.10),
            Ink(red: 0.20, green: 0.78, blue: 0.35),
            Ink(red: 0.12, green: 0.55, blue: 1),
            Ink(red: 0.66, green: 0.32, blue: 0.93),
            Ink(red: 1, green: 0.35, blue: 0.70),
            Ink(red: 1, green: 1, blue: 1)
        ]
    }

    let id: UUID
    let kind: Kind
    var points: [CGPoint]
    let ink: Ink
    let lineWidth: CGFloat

    init(kind: Kind, points: [CGPoint], ink: Ink, lineWidth: CGFloat) {
        id = UUID()
        self.kind = kind
        self.points = points
        self.ink = ink
        self.lineWidth = lineWidth
    }
}
