import ArchcarKit
import SwiftUI

/// The shell's measurements, all off the desktop's scales.
///
/// The phone is the desktop at its Comfortable density: the row a pointer
/// can hit at 26 points is too small for a finger.
enum ShellMetrics {
    static let density = Theme.Density.comfortable

    static var row: CGFloat { scaled(density.row) }
    static var sectionHeader: CGFloat { scaled(density.sectionHeader) }
    static let rail = CGFloat(Theme.Space.rail)
    static let gap = CGFloat(Theme.Space.md)
    static let tight = CGFloat(Theme.Space.xs)
    static let hair = CGFloat(Theme.Space.hair)
    static var rowIcon: CGFloat { scaled(Theme.Size.rowIcon) }
    static var icon: CGFloat { scaled(Theme.Size.icon) }
    static let dot = CGFloat(Theme.Size.dot)
    static let rowRadius = CGFloat(Theme.Radius.sm)
    static let border = CGFloat(Theme.Size.border)

    /// The sidebar's width: the desktop's narrowest on a phone, where the
    /// pane needs the room, and its default where there is room for both.
    static func sidebarWidth(compact: Bool) -> CGFloat {
        CGFloat(compact ? Theme.Size.sidebarMin : Theme.Size.sidebarDefault)
    }

    /// The strip left when the sidebar is hidden: its toggle and nothing else.
    static var collapsedRail: CGFloat { row + rail }

    private static func scaled(_ value: Double) -> CGFloat {
        UIFontMetrics.default.scaledValue(for: CGFloat(value))
    }
}
