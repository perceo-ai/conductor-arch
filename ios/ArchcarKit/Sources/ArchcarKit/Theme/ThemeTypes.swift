import Foundation

/// A straight-alpha sRGB colour, each part 0 to 1.
public struct ColorComponents: Sendable, Equatable {
    public let red: Double
    public let green: Double
    public let blue: Double
    public let alpha: Double

    public init(red: Double, green: Double, blue: Double, alpha: Double) {
        self.red = red
        self.green = green
        self.blue = blue
        self.alpha = alpha
    }
}

/// One named text style from the desktop's type scale, written at its
/// default font size.
public struct TextStyleToken: Sendable, Equatable {
    public enum Family: Sendable, Equatable {
        /// Interface text.
        case sans
        /// Branches, paths, code and diffs.
        case mono
        /// Terminal output.
        case terminal
    }

    public let family: Family
    /// Font size in points.
    public let size: Double
    /// The CSS-style numeric weight, 400 to 700.
    public let weight: Int
    /// Line height as a multiple of the size.
    public let lineHeight: Double
    /// Extra letter spacing in points.
    public let tracking: Double
    /// Whether the text is set in capitals.
    public let uppercase: Bool
}

/// The measurements that change with the desktop's density setting.
public struct DensityToken: Sendable, Equatable {
    /// The height of a sidebar or list row.
    public let row: Double
    /// The height of a sidebar navigation button.
    public let navRow: Double
    /// The height of a section header.
    public let sectionHeader: Double
    /// Padding inside cards and detail rows.
    public let cardPadding: Double
}

extension TextStyleToken {
    /// The size the phone sets this style at, in points, before Dynamic Type.
    /// Interface text follows the desktop's "UI font size" setting; code and
    /// terminal text keep their own size, as they do on the desktop.
    public func points(uiSize: Double) -> Double {
        let factor = family == .sans ? uiSize / Theme.TypeScale.baseSize : 1
        return size * factor
    }

    /// The size the font is drawn at: `points(uiSize:)` run once through
    /// Dynamic Type's scaling, which the app takes from `UIFontMetrics`.
    public func scaledPoints(uiSize: Double, scale: (Double) -> Double) -> Double {
        scale(points(uiSize: uiSize))
    }

    /// The size this style draws at in a density that keeps the desktop's
    /// own size -- the sidebar's Compact density -- instead of one recomputed
    /// from the phone's "UI font size" setting.
    public var compactPoints: Double { size }

    /// `scaledPoints(uiSize:scale:)`, but for `compactPoints`: Dynamic
    /// Type's scale applied directly to the desktop's own size, so the
    /// sidebar scales its own smaller base rather than the regular
    /// interface's `uiSize`-scaled one.
    public func compactScaledPoints(scale: (Double) -> Double) -> Double {
        scale(compactPoints)
    }
}
