/// How the phone shell arranges its sidebar and pane.
public enum MobileShellLayout: Equatable, Sendable {
    case split
    case stacked

    /// Below this width the sidebar and pane cannot share the screen.
    public static let stackedWidth: Double = 600

    public static func forWidth(_ width: Double) -> Self {
        width < stackedWidth ? .stacked : .split
    }
}

extension MobileShellLayout {
    /// Whether a daemon switch (which always routes to `.attention`) should
    /// also force the sidebar open. Only stacked (portrait) layouts need the
    /// nudge back to the sidebar — `ShellState.show(.attention)` already
    /// hides it there; split layouts never auto-reopened it and must not
    /// start now.
    public var reopensSidebarOnDaemonSwitch: Bool { self == .stacked }
}
