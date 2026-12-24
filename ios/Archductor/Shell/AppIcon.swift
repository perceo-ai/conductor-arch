import ArchcarKit
import SwiftUI

/// The app's glyphs, named for what they mean.
///
/// The desktop draws Lucide outlines. These are the system symbols closest to
/// each, kept in one table so every screen draws the same glyph for the same
/// thing and a change of icon set is a change to this file.
enum AppIcon: String {
    case sidebar = "sidebar.left"
    case machine = "desktopcomputer"
    case dashboard = "square.grid.2x2"
    case attention = "exclamationmark.circle"
    case history = "clock.arrow.circlepath"
    case settings = "gearshape"
    case filter = "line.3.horizontal.decrease"
    case search = "magnifyingglass"
    case add = "plus"
    case more = "ellipsis"
    case archductor = "target"
    case watching = "eye"
    case expanded = "chevron.down"
    case folded = "chevron.right"
    case inUse = "checkmark"
    case clear = "xmark.circle.fill"
    case branch = "arrow.triangle.branch"
    case sidePanel = "sidebar.right"
    case transfer = "arrow.right.circle"
    case chats = "bubble.left.and.bubble.right"

    var image: Image { Image(systemName: rawValue) }
}

extension GitStateKind {
    /// The glyph that says where a workspace's branch stands.
    var symbolName: String {
        switch self {
        case .noChanges: "circle.dashed"
        case .noPullRequest: "arrow.triangle.branch"
        case .uncommitted: "dot.circle"
        case .unpushed: "arrow.up.circle"
        case .checksRunning: "circle.dotted"
        case .checksFailed: "xmark.circle"
        case .checksUnknown: "arrow.triangle.pull"
        case .behindBase: "arrow.down.circle"
        case .ready: "checkmark.circle"
        case .merged: "arrow.triangle.merge"
        case .closed: "circle.slash"
        }
    }
}
