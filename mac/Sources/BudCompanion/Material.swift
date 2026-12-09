import AppKit
import SwiftUI

enum Paper {
    static var recessed: Color {
        themed(light: 0xF2F1ED, dark: 0x141512, contrastLight: 0xE5E6EA,
                contrastDark: 0x0C0D10, studio: (0xECEEF2, 0x101216), paper: (0xEFEFF1, 0x111215))
    }
    static var canvas: Color {
        themed(light: 0xFAF9F7, dark: 0x181915,
                studio: (0xF5F6F8, 0x14161A), paper: (0xF7F7F8, 0x18191D))
    }
    static var elevated: Color {
        themed(light: 0xFFFFFF, dark: 0x1E1F1B,
                studio: (0xFFFFFF, 0x1D2026), paper: (0xFFFFFF, 0x22242A))
    }
    static var overlay: Color {
        themed(light: 0xFFFFFF, dark: 0x242521,
                studio: (0xFFFFFF, 0x262A31), paper: (0xFFFFFF, 0x2A2D35))
    }
    static let selected = dynamic(light: 0x000000, dark: 0xFFFFFF, lightAlpha: 0.06, darkAlpha: 0.08)
    static let ctaBg = inkPrimary
    static let ctaFg = dynamic(light: 0xFAF9F7, dark: 0x181915)
    static let nowRed = dynamic(light: 0xD9483B, dark: 0xF26B5B)

    // Borders.
    static let hairline = dynamic(
        light: 0xE7E4DD,
        dark: 0xFFFFFF,
        contrastLight: 0x7D828C,
        contrastDark: 0xFFFFFF,
        darkAlpha: 0.085,
        contrastDarkAlpha: 0.35)
    static let borderSubtle = hairline
    static let borderStrong = dynamic(
        light: 0xD0CCC2,
        dark: 0xFFFFFF,
        contrastLight: 0x5E636E,
        contrastDark: 0xFFFFFF,
        darkAlpha: 0.16,
        contrastDarkAlpha: 0.48)
    static let borderFocus = dynamic(light: 0x73726A, dark: 0xA3A3A3)
    static let inkRule = borderStrong

    // Interactive fills & inline code pills.
    static let fillSubtle = dynamic(
        light: 0x1C1B18, dark: 0xF2F2EF, lightAlpha: 0.05, darkAlpha: 0.065)
    static let fillHover = dynamic(
        light: 0x1C1B18, dark: 0xF2F2EF, lightAlpha: 0.08, darkAlpha: 0.095)
    static let fillPressed = dynamic(
        light: 0x1C1B18, dark: 0xF2F2EF, lightAlpha: 0.12, darkAlpha: 0.14)
    static let codeChipFill = dynamic(
        light: 0x1C1B18, dark: 0xFFFFFF, lightAlpha: 0.065, darkAlpha: 0.08)
    static let codeChipBorder = dynamic(
        light: 0x1C1B18, dark: 0xFFFFFF, lightAlpha: 0.10, darkAlpha: 0.12)

    // 4-tier ink hierarchy.
    static let inkPrimary = dynamic(light: 0x1C1B18, dark: 0xF4F3EF)
    static let inkSecondary = dynamic(light: 0x5E5D57, dark: 0xA4A39B)
    static let inkMuted = dynamic(
        light: 0x7A7971, dark: 0x828179, contrastLight: 0x5E5D57, contrastDark: 0xA4A39B)
    static let inkFaint = dynamic(
        light: 0xA09E95, dark: 0x5D5C56, contrastLight: 0x7A7971, contrastDark: 0x828179)
    static let placeholder = dynamic(
        light: 0x73726A, dark: 0x8D8C84)

    // Accent and citation colors.
    static let accent = dynamic(light: 0x4B657D, dark: 0x7BB3EB)
    static let accentFill = accent.opacity(0.09)
    static let citationInk = dynamic(light: 0x1E4E79, dark: 0x8FC4FA)
    static let citationFill = dynamic(
        light: 0x1E4E79, dark: 0x8FC4FA, lightAlpha: 0.10, darkAlpha: 0.18)
    static let citationBorder = dynamic(
        light: 0x1E4E79, dark: 0x8FC4FA, lightAlpha: 0.28, darkAlpha: 0.35)

    // Transient decision stamps, and genuine failures.
    static let approveInk = dynamic(light: 0x0F6B46, dark: 0x4ADE9F)
    static let approveFill = dynamic(light: 0xEAF6F0, dark: 0x163227)
    static let denyInk = dynamic(light: 0xA83224, dark: 0xF28472)
    static let denyFill = dynamic(light: 0xFCEEEB, dark: 0x3A201C)
    static let errorInk = dynamic(light: 0xB42318, dark: 0xF87171)

    // Tight radii.
    static let radiusXS: CGFloat = 4
    static let radiusSM: CGFloat = 6
    static let radiusMD: CGFloat = 10
    static let radiusLG: CGFloat = 12

    // Aliases kept for readability across existing views.
    static var surface: Color { canvas }
    static let ink = inkPrimary

    enum Typography {
        static let wordmark = Fonts.wordmark(size: 13)
        static var h1: Font { Fonts.sans(size: 20, weight: Fonts.OpticalWeight.bold) }
        static var h2: Font { Fonts.sans(size: 16.5, weight: Fonts.OpticalWeight.semibold) }
        static var h3: Font { Fonts.sans(size: 14.5, weight: Fonts.OpticalWeight.semibold) }
        static var body: Font { Fonts.sans(size: 14, weight: Fonts.OpticalWeight.regular) }
        static var callout: Font { Fonts.sans(size: 13, weight: Fonts.OpticalWeight.regular) }
        static var label: Font { Fonts.sans(size: 12.5, weight: Fonts.OpticalWeight.medium) }
        static var caption: Font { Fonts.sans(size: 11.5, weight: Fonts.OpticalWeight.regular) }
        static var captionMedium: Font { Fonts.sans(size: 11.5, weight: Fonts.OpticalWeight.medium) }
        /// Archival metadata: dates, step counts, timers, language labels, "Approval 1 of 3".
        static let ledgerMeta = Fonts.mono(size: 11, bold: false, tabularDigits: true)
        static let code = Fonts.mono(size: 12.5, bold: false)
        static let codeBold = Fonts.mono(size: 12.5, bold: true)

        static let h1Tracking = Fonts.HeadingTracking.h1
        static let h2Tracking = Fonts.HeadingTracking.h2
        static let h3Tracking = Fonts.HeadingTracking.h3
    }

    /// A colour that follows light, dark, and Increase Contrast. Without a contrast value the
    /// normal one is used.
    static func dynamic(
        light: UInt32,
        dark: UInt32,
        contrastLight: UInt32? = nil,
        contrastDark: UInt32? = nil,
        lightAlpha: CGFloat = 1,
        darkAlpha: CGFloat = 1,
        contrastLightAlpha: CGFloat? = nil,
        contrastDarkAlpha: CGFloat? = nil
    ) -> Color {
        themed(
            light: light, dark: dark, contrastLight: contrastLight, contrastDark: contrastDark,
            lightAlpha: lightAlpha, darkAlpha: darkAlpha,
            contrastLightAlpha: contrastLightAlpha, contrastDarkAlpha: contrastDarkAlpha)
    }

    private static func themed(
        light: UInt32,
        dark: UInt32,
        contrastLight: UInt32? = nil,
        contrastDark: UInt32? = nil,
        lightAlpha: CGFloat = 1,
        darkAlpha: CGFloat = 1,
        contrastLightAlpha: CGFloat? = nil,
        contrastDarkAlpha: CGFloat? = nil,
        studio: (UInt32, UInt32)? = nil,
        paper: (UInt32, UInt32)? = nil
    ) -> Color {
        Color(nsColor: NSColor(name: nil) { appearance in
            let match = appearance.bestMatch(from: [
                .aqua, .darkAqua, .accessibilityHighContrastAqua,
                .accessibilityHighContrastDarkAqua,
            ])
            let alternate: (UInt32, UInt32)? = switch AppearanceSettings.activeTheme {
            case .stone: nil
            case .studio: studio
            case .paper: paper
            }
            let light = alternate?.0 ?? light
            let dark = alternate?.1 ?? dark
            let hex: UInt32
            let alpha: CGFloat
            switch match {
            case .accessibilityHighContrastAqua:
                hex = contrastLight ?? light
                alpha = contrastLightAlpha ?? lightAlpha
            case .accessibilityHighContrastDarkAqua:
                hex = contrastDark ?? dark
                alpha = contrastDarkAlpha ?? darkAlpha
            case .darkAqua:
                hex = dark
                alpha = darkAlpha
            default:
                hex = light
                alpha = lightAlpha
            }
            return NSColor(
                srgbRed: CGFloat(hex >> 16 & 0xFF) / 255,
                green: CGFloat(hex >> 8 & 0xFF) / 255,
                blue: CGFloat(hex & 0xFF) / 255,
                alpha: alpha)
        })
    }
}

extension View {
    /// A paper surface with a hairline edge and a tight dual lift, shaped by `shape`.
    func surface<S: Shape>(
        _ shape: S,
        lift: CGFloat = 1,
        fill: Color = Paper.canvas,
        border: Color = Paper.borderSubtle,
        borderWidth: CGFloat = 0.5
    ) -> some View {
        modifier(PaperSurface(
            shape: shape, lift: lift, fill: fill, border: border, borderWidth: borderWidth))
    }
}

private struct PaperSurface<S: Shape>: ViewModifier {
    let shape: S
    let lift: CGFloat
    let fill: Color
    let border: Color
    let borderWidth: CGFloat
    @Environment(\.colorScheme) private var scheme

    func body(content: Content) -> some View {
        let _ = AppearanceSettings.shared.revision
        content
            .background(shape.fill(fill))
            .overlay(shape.stroke(border, lineWidth: borderWidth))
            // Razor-sharp 0.5pt light-alpha rim on dark floating panels over light wallpapers/apps.
            .overlay(
                shape.stroke(
                    .white.opacity(scheme == .dark && lift > 0 ? 0.10 : 0),
                    lineWidth: 0.5)
            )
            .shadow(color: .black.opacity((scheme == .dark ? 0.22 : 0.05) * lift), radius: 1, y: 0.5)
            .shadow(color: .black.opacity((scheme == .dark ? 0.30 : 0.08) * lift), radius: 8 * lift, y: 3 * lift)
    }
}


private struct StoneAppearanceModifier: ViewModifier {
    func body(content: Content) -> some View {
        let appearance = AppearanceSettings.shared
        let _ = appearance.revision
        content.preferredColorScheme(appearance.preferredColorScheme)
    }
}

extension View {
    func stoneAppearance() -> some View {
        modifier(StoneAppearanceModifier())
    }
}
