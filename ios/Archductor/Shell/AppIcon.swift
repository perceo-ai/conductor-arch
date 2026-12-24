import ArchcarKit
import SwiftUI

/// The app's glyphs, named for what they mean.
///
/// These are the desktop's own: its Lucide outlines, written into the asset
/// catalog (`Icons/<id>`) by the same Rune test that writes the theme. A raw
/// value is the desktop's id for the glyph.
enum AppIcon: String {
    case sidebar = "panel-left"
    case machine = "monitor"
    case dashboard = "layout-dashboard"
    case attention = "alert-circle"
    case history = "history"
    case settings = "settings"
    case filter = "search"
    case add = "plus"
    case more = "ellipsis"
    case archductor = "radar"
    case watching = "eye"
    case expanded = "chevron-down"
    case folded = "chevron-right"
    case clear = "circle-x"
    case branch = "git-branch"
    case sidePanel = "panel-right"
    case transfer = "arrow-right-circle"
    case chats = "message-circle"
    case summary = "file-text"
    case files = "folder"
    case changes = "git-compare"
    case checks = "circle-check"
    case todos = "list-checks"
    case setup = "bolt"
    case run = "play"
    case terminal = "terminal"
    case stop = "square"
    case send = "arrow-up"
    case refresh = "refresh"
    case edit = "pencil"
    case usage = "gauge"
    case agents = "users"
    case repair = "wrench"
    case external = "external-link"

    static let search = AppIcon.filter

    /// The tick a system menu puts beside the choice in force. Menus draw
    /// system symbols only.
    static let menuCheck = "checkmark"

    // On the main actor, as every view is: Xcode 16 refuses to make one
    // anywhere else.
    @MainActor var image: Glyph { Glyph(rawValue) }
    /// For a chevron or a mark beside small text.
    @MainActor var small: Glyph { Glyph(rawValue, size: ShellMetrics.iconSmall) }
}

/// One glyph, by the desktop's id or by a system symbol's name.
///
/// Screens written before the desktop's set was on the phone name system
/// symbols. Those with a counterpart in the set are drawn from it, so every
/// screen shows the same glyph for the same thing; the rest stay as they are.
struct Glyph: View {
    private let name: String
    private let size: CGFloat?

    init(_ name: String, size: CGFloat? = nil) {
        self.name = Self.counterpart[name] ?? name
        self.size = size
    }

    var body: some View {
        let asset = "Icons/\(name)"
        if UIImage(named: asset) != nil {
            let side = size ?? ShellMetrics.icon
            Image(asset)
                .renderingMode(.template)
                .resizable()
                .scaledToFit()
                .frame(width: side, height: side)
        } else if let size {
            Image(systemName: name).font(.system(size: size))
        } else {
            Image(systemName: name)
        }
    }

    /// System symbols the older screens use, and the desktop's glyph for each.
    private static let counterpart: [String: String] = [
        "chevron.right": "chevron-right",
        "chevron.down": "chevron-down",
        "bubble.left": "message-circle",
        "bubble.left.and.bubble.right": "message-circle",
        "folder": "folder",
        "doc": "file",
        "doc.text": "file-text",
        "exclamationmark.triangle": "alert",
        "exclamationmark.circle": "alert-circle",
        "checkmark": "check",
        "checkmark.circle": "circle-check",
        "xmark.circle": "circle-x",
        "checklist": "list-checks",
        "plus": "plus",
        "pencil": "pencil",
        "arrow.up": "arrow-up",
        "arrow.up.circle": "arrow-up-circle",
        "arrow.down.circle": "arrow-down-circle",
        "arrow.triangle.branch": "git-branch",
        "arrow.triangle.pull": "git-pull-request",
        "arrow.triangle.merge": "git-merge",
        "arrow.up.forward.square": "external-link",
        "scope": "radar",
        "magnifyingglass": "search",
        "gearshape": "settings",
        "desktopcomputer": "monitor",
        "terminal": "terminal",
        "questionmark.circle": "circle-help",
    ]
}

extension GitStateKind {
    /// The glyph that says where a workspace's branch stands: the desktop's
    /// table (`ui/git_glyph.rs`).
    var symbolName: String {
        switch self {
        case .noChanges: "circle-dashed"
        case .noPullRequest: "git-branch"
        case .uncommitted: "circle-dot"
        case .unpushed: "arrow-up-circle"
        case .checksRunning: "loader-circle"
        case .checksFailed: "circle-x"
        case .checksUnknown: "git-pull-request"
        case .behindBase: "arrow-down-circle"
        case .ready: "circle-check"
        case .merged: "git-merge"
        case .closed: "circle-slash"
        }
    }
}
