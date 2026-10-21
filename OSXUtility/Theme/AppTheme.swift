import SwiftUI
import AppKit

// MARK: - WhiteSur-inspired macOS palette

extension Color {
    
    // MARK: - Brand Colors
    
    /// macOS system blue used for primary actions and selection.
    static let brandPrimary = Color(hex: 0x007AFF)
    
    /// Brighter blue for restrained highlights.
    static let brandLight = Color(hex: 0x4DA3FF)
    
    /// Warm accent tuned for readable labels in both appearances.
    static let brandAccent = Color(nsColor: NSColor(name: nil) { appearance in
        appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            ? NSColor(red: 1.0, green: 0.62, blue: 0.04, alpha: 1.0)
            : NSColor(red: 0.68, green: 0.30, blue: 0.0, alpha: 1.0)
    })
    
    /// Soft amber for in-progress states.
    static let brandAmber = Color(hex: 0xFFB340)
    
    // MARK: - Adaptive Surfaces
    
    /// Main canvas: a cool, near-white gray in light mode and a deep neutral in dark mode.
    static let surfacePrimary = Color(nsColor: NSColor(name: nil) { appearance in
        appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            ? NSColor(red: 0.105, green: 0.105, blue: 0.115, alpha: 1.0)
            : NSColor(red: 0.953, green: 0.953, blue: 0.965, alpha: 1.0)
    })
    
    /// Secondary grouped surface for subtle separation.
    static let surfaceSecondary = Color(nsColor: NSColor(name: nil) { appearance in
        appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            ? NSColor(red: 0.16, green: 0.16, blue: 0.175, alpha: 1.0)
            : NSColor(red: 0.918, green: 0.922, blue: 0.937, alpha: 1.0)
    })
    
    /// Elevated cards and text areas.
    static let surfaceElevated = Color(nsColor: NSColor(name: nil) { appearance in
        appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            ? NSColor(red: 0.135, green: 0.135, blue: 0.15, alpha: 1.0)
            : NSColor(red: 1.0, green: 1.0, blue: 1.0, alpha: 1.0)
    })
    
    /// Hairline borders and separators.
    static let surfaceTertiary = Color(nsColor: NSColor(name: nil) { appearance in
        appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            ? NSColor(red: 0.30, green: 0.30, blue: 0.32, alpha: 1.0)
            : NSColor(red: 0.82, green: 0.82, blue: 0.85, alpha: 1.0)
    })
    
    // MARK: - Semantic Text Colors
    
    /// Primary and secondary labels use native adaptive system colors.
    static let textPrimary = Color(nsColor: .labelColor)
    
    static let textSecondary = Color(nsColor: .secondaryLabelColor)
    
    static let textTertiary = Color(nsColor: .tertiaryLabelColor)
    
    /// Text on primary brand color
    static let textOnPrimary = Color.white
    
    /// Text on the adaptive accent fill.
    static let textOnAccent = Color(nsColor: NSColor(name: nil) { appearance in
        appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua ? .black : .white
    })
    
    // MARK: - Semantic Colors
    
    /// Success state
    static let statusSuccess = Color(nsColor: .systemGreen)
    
    /// Warning state
    static let statusWarning = Color(nsColor: .systemOrange)
    
    /// Error state
    static let statusError = Color(nsColor: .systemRed)
    
    /// Info state
    static let statusInfo = Color(nsColor: .systemBlue)
    
    // MARK: - Hex Initializer
    
    init(hex: UInt, alpha: Double = 1.0) {
        self.init(
            .sRGB,
            red: Double((hex >> 16) & 0xFF) / 255.0,
            green: Double((hex >> 8) & 0xFF) / 255.0,
            blue: Double(hex & 0xFF) / 255.0,
            opacity: alpha
        )
    }
}

// MARK: - Gradients

extension LinearGradient {
    
    /// Primary brand gradient
    static let brandGradient = LinearGradient(
        colors: [Color.brandLight, Color.brandPrimary],
        startPoint: .topLeading,
        endPoint: .bottomTrailing
    )
    
    /// Neutral surface fill retained for existing call sites.
    static let surfaceGradient = LinearGradient(
        colors: [Color.surfacePrimary, Color.surfacePrimary],
        startPoint: .top,
        endPoint: .bottom
    )
    
    /// Restrained warm gradient for update actions.
    static let accentGradient = LinearGradient(
        colors: [Color.brandAmber, Color.brandAccent],
        startPoint: .topLeading,
        endPoint: .bottomTrailing
    )
    
    /// Neutral toolbar fill retained for existing call sites.
    static let toolbarGradient = LinearGradient(
        colors: [
            Color.surfacePrimary,
            Color.surfacePrimary
        ],
        startPoint: .top,
        endPoint: .bottom
    )
}

// MARK: - App Theme Configuration

struct AppTheme {
    
    // MARK: - Spacing
    
    static let spacingXS: CGFloat = 4
    static let spacingSM: CGFloat = 8
    static let spacingMD: CGFloat = 12
    static let spacingLG: CGFloat = 16
    static let spacingXL: CGFloat = 24
    static let spacingXXL: CGFloat = 32
    
    // MARK: - Corner Radius
    
    static let radiusSM: CGFloat = 6
    static let radiusMD: CGFloat = 10
    static let radiusLG: CGFloat = 14
    static let radiusXL: CGFloat = 18
    
    // MARK: - Shadows
    
    static let shadowLight = ShadowStyle(
        color: Color.black.opacity(0.045),
        radius: 5,
        x: 0,
        y: 2
    )
    
    static let shadowMedium = ShadowStyle(
        color: Color.black.opacity(0.07),
        radius: 10,
        x: 0,
        y: 4
    )
    
    static let shadowHeavy = ShadowStyle(
        color: Color.black.opacity(0.11),
        radius: 20,
        x: 0,
        y: 8
    )
    
    struct ShadowStyle {
        let color: Color
        let radius: CGFloat
        let x: CGFloat
        let y: CGFloat
    }
}

// MARK: - Button Styles

struct PrimaryButtonStyle: ButtonStyle {
    @Environment(\.isEnabled) private var isEnabled
    
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(isEnabled ? Color.textOnPrimary : Color.textSecondary)
            .padding(.horizontal, AppTheme.spacingLG)
            .padding(.vertical, AppTheme.spacingSM)
            .background(
                Group {
                    if isEnabled {
                        LinearGradient.brandGradient
                    } else {
                        Color.surfaceTertiary
                    }
                }
            )
            .clipShape(RoundedRectangle(cornerRadius: AppTheme.radiusMD, style: .continuous))
            .opacity(configuration.isPressed ? 0.88 : 1)
            .animation(.easeOut(duration: 0.12), value: configuration.isPressed)
    }
}

struct SecondaryButtonStyle: ButtonStyle {
    @Environment(\.isEnabled) private var isEnabled
    
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.subheadline.weight(.medium))
            .foregroundStyle(isEnabled ? Color.brandPrimary : Color.textTertiary)
            .padding(.horizontal, AppTheme.spacingLG)
            .padding(.vertical, AppTheme.spacingSM)
            .background(Color.surfaceElevated)
            .clipShape(RoundedRectangle(cornerRadius: AppTheme.radiusMD, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: AppTheme.radiusMD, style: .continuous)
                    .stroke(isEnabled ? Color.brandPrimary.opacity(0.22) : Color.surfaceTertiary.opacity(0.5), lineWidth: 1)
            )
            .opacity(configuration.isPressed ? 0.82 : 1)
            .animation(.easeOut(duration: 0.12), value: configuration.isPressed)
    }
}

struct AccentButtonStyle: ButtonStyle {
    @Environment(\.isEnabled) private var isEnabled
    
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(isEnabled ? Color.textOnAccent : Color.textSecondary)
            .padding(.horizontal, AppTheme.spacingLG)
            .padding(.vertical, AppTheme.spacingSM)
            .background(isEnabled ? Color.brandAccent : Color.surfaceTertiary)
            .clipShape(RoundedRectangle(cornerRadius: AppTheme.radiusMD, style: .continuous))
            .opacity(configuration.isPressed ? 0.88 : 1)
            .animation(.easeOut(duration: 0.12), value: configuration.isPressed)
    }
}

// MARK: - Button Style Extensions

extension ButtonStyle where Self == PrimaryButtonStyle {
    static var themePrimary: PrimaryButtonStyle { PrimaryButtonStyle() }
}

extension ButtonStyle where Self == SecondaryButtonStyle {
    static var themeSecondary: SecondaryButtonStyle { SecondaryButtonStyle() }
}

extension ButtonStyle where Self == AccentButtonStyle {
    static var themeAccent: AccentButtonStyle { AccentButtonStyle() }
}

// MARK: - Card View Modifier

struct CardStyle: ViewModifier {
    var padding: CGFloat = AppTheme.spacingLG
    var cornerRadius: CGFloat = AppTheme.radiusLG
    
    func body(content: Content) -> some View {
        content
            .padding(padding)
            .background(Color.surfaceElevated)
            .clipShape(RoundedRectangle(cornerRadius: cornerRadius, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                    .stroke(Color.surfaceTertiary.opacity(0.45), lineWidth: 0.7)
            )
            .shadow(
                color: AppTheme.shadowLight.color,
                radius: AppTheme.shadowLight.radius,
                x: AppTheme.shadowLight.x,
                y: AppTheme.shadowLight.y
            )
    }
}

extension View {
    func cardStyle(padding: CGFloat = AppTheme.spacingLG, cornerRadius: CGFloat = AppTheme.radiusLG) -> some View {
        modifier(CardStyle(padding: padding, cornerRadius: cornerRadius))
    }
}

// MARK: - Panel Header Style

struct PanelHeaderStyle: ViewModifier {
    func body(content: Content) -> some View {
        content
            .padding(.horizontal, AppTheme.spacingLG)
            .padding(.vertical, AppTheme.spacingMD)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(.regularMaterial)
            .overlay(alignment: .bottom) {
                Rectangle()
                    .fill(Color.surfaceTertiary.opacity(0.45))
                    .frame(height: 0.7)
            }
    }
}

extension View {
    func panelHeaderStyle() -> some View {
        modifier(PanelHeaderStyle())
    }
}

// MARK: - Theme Preview

#Preview("Theme Showcase") {
    ThemeShowcaseView()
}

struct ThemeShowcaseView: View {
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: AppTheme.spacingXL) {
                
                // Header with gradient
                VStack(alignment: .leading, spacing: AppTheme.spacingSM) {
                    Text("Sun-Inspired Theme")
                        .font(.largeTitle.weight(.bold))
                        .foregroundStyle(Color.textPrimary)
                    
                    Text("Late-2000s enterprise aesthetic with soft contrast")
                        .font(.body)
                        .foregroundStyle(Color.textSecondary)
                }
                .padding(AppTheme.spacingXL)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(LinearGradient.toolbarGradient)
                
                VStack(spacing: AppTheme.spacingXL) {
                    
                    // Color Palette
                    VStack(alignment: .leading, spacing: AppTheme.spacingMD) {
                        Text("Color Palette")
                            .font(.headline)
                            .foregroundStyle(Color.textPrimary)
                        
                        HStack(spacing: AppTheme.spacingMD) {
                            ColorSwatch(color: Color.brandPrimary, name: "Primary")
                            ColorSwatch(color: Color.brandLight, name: "Light")
                            ColorSwatch(color: Color.brandAccent, name: "Accent")
                            ColorSwatch(color: Color.brandAmber, name: "Amber")
                        }
                    }
                    .cardStyle()
                    
                    // Buttons
                    VStack(alignment: .leading, spacing: AppTheme.spacingMD) {
                        Text("Buttons")
                            .font(.headline)
                            .foregroundStyle(Color.textPrimary)
                        
                        HStack(spacing: AppTheme.spacingMD) {
                            Button("Primary Action") {}
                                .buttonStyle(.themePrimary)
                            
                            Button("Secondary") {}
                                .buttonStyle(.themeSecondary)
                            
                            Button("Accent") {}
                                .buttonStyle(.themeAccent)
                        }
                    }
                    .cardStyle()
                    
                    // Typography
                    VStack(alignment: .leading, spacing: AppTheme.spacingMD) {
                        Text("Typography")
                            .font(.headline)
                            .foregroundStyle(Color.textPrimary)
                        
                        VStack(alignment: .leading, spacing: AppTheme.spacingSM) {
                            Text("Primary Text - Dark Slate")
                                .font(.body)
                                .foregroundStyle(Color.textPrimary)
                            
                            Text("Secondary Text - Muted for supporting content")
                                .font(.body)
                                .foregroundStyle(Color.textSecondary)
                            
                            Text("Tertiary Text - Disabled or hints")
                                .font(.body)
                                .foregroundStyle(Color.textTertiary)
                        }
                    }
                    .cardStyle()
                    
                    // Status Colors
                    VStack(alignment: .leading, spacing: AppTheme.spacingMD) {
                        Text("Status Indicators")
                            .font(.headline)
                            .foregroundStyle(Color.textPrimary)
                        
                        HStack(spacing: AppTheme.spacingLG) {
                            StatusBadge(color: Color.statusSuccess, label: "Success")
                            StatusBadge(color: Color.statusWarning, label: "Warning")
                            StatusBadge(color: Color.statusError, label: "Error")
                            StatusBadge(color: Color.statusInfo, label: "Info")
                        }
                    }
                    .cardStyle()
                }
                .padding(.horizontal, AppTheme.spacingXL)
            }
        }
        .background(Color.surfacePrimary)
    }
}

private struct ColorSwatch: View {
    let color: Color
    let name: String
    
    var body: some View {
        VStack(spacing: AppTheme.spacingSM) {
            RoundedRectangle(cornerRadius: AppTheme.radiusMD)
                .fill(color)
                .frame(width: 60, height: 40)
                .overlay(
                    RoundedRectangle(cornerRadius: AppTheme.radiusMD)
                        .stroke(Color.surfaceTertiary.opacity(0.3), lineWidth: 1)
                )
            
            Text(name)
                .font(.caption)
                .foregroundStyle(Color.textSecondary)
        }
    }
}

private struct StatusBadge: View {
    let color: Color
    let label: String
    
    var body: some View {
        HStack(spacing: AppTheme.spacingXS) {
            Circle()
                .fill(color)
                .frame(width: 8, height: 8)
            
            Text(label)
                .font(.caption)
                .foregroundStyle(Color.textSecondary)
        }
        .padding(.horizontal, AppTheme.spacingMD)
        .padding(.vertical, AppTheme.spacingSM)
        .background(color.opacity(0.1))
        .clipShape(Capsule())
    }
}
