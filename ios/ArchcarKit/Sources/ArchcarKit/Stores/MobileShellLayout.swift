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
