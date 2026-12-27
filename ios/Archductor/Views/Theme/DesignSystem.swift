import ArchcarKit
import SwiftUI

/// The desktop's theme roles under the names the phone's views use.
///
/// `Palette` is generated from the desktop's theme tokens (`make ios-theme`),
/// so a surface here is the same colour as the same surface there. Views name
/// a role and never carry a colour value.
extension Palette {
    // Surfaces, back to front. In dark each step is lighter than the last; in
    // light the page is grey and what sits on it is white. Views name the role,
    // so neither theme needs a special case.

    /// The window behind everything: list screens, forms, settings.
    var bg: Color { Color(components: surfaceWindow) }
    /// Sidebar, docked panels, tab bars.
    var chrome: Color { Color(components: surfacePanel) }
    /// The desktop's main content surface: a conversation, or a group of rows.
    var content: Color { Color(components: surfaceContent) }
    /// A control resting on content.
    var raised: Color { Color(components: surfaceRaised) }
    /// Floating above content, like the composer.
    var popover: Color { Color(components: surfaceOverlay) }

    /// For a view that paints its own surface when the one behind should show.
    var clear: Color { .clear }

    /// Pressed or selected. Translucent, so it works on every surface.
    var selected: Color { Color(components: overlaySelected) }
    /// The dimmer behind something modal.
    var scrim: Color { Color(components: overlayScrim) }

    var textStrong: Color { Color(components: textHeading) }
    var text: Color { Color(components: textBody) }
    var textMuted: Color { Color(components: textLabel) }
    /// Below reading contrast on purpose: chevrons, timestamps, disabled glyphs.
    var textQuiet: Color { Color(components: textFaint) }

    var accent: Color { Color(components: accentFill) }
    var accentOn: Color { Color(components: accentOnFill) }

    var border: Color { Color(components: borderHairline) }
    var borderHeavy: Color { Color(components: borderStrong) }

    var success: Color { Color(components: statusSuccess) }
    var warning: Color { Color(components: statusWarning) }
    var danger: Color { Color(components: statusError) }

    /// The four tint pairs the desktop uses for chips and inline status.
    func tint(_ kind: TintKind) -> (fill: Color, ink: Color) {
        let pair: (ColorComponents, ColorComponents) = switch kind {
        case .positive: (tintPositiveBackground, tintPositiveForeground)
        case .negative: (tintNegativeBackground, tintNegativeForeground)
        case .warning: (tintWarningBackground, tintWarningForeground)
        case .info: (tintInfoBackground, tintInfoForeground)
        }
        return (Color(components: pair.0), Color(components: pair.1))
    }

    var codeSurface: Color { Color(components: surfaceCode) }
    var codeText: Color { Color(components: codeForeground) }
    var diffAdd: Color { Color(components: diffAddedAccent) }
    var diffDelete: Color { Color(components: diffRemovedAccent) }
    var diffAddBackground: Color { Color(components: diffAddedBackground) }
    var diffDeleteBackground: Color { Color(components: diffRemovedBackground) }
}

enum TintKind { case positive, negative, warning, info }

/// Radii and insets off the desktop's scales.
enum Metrics {
    static let radiusSmall = CGFloat(Theme.Radius.sm)
    static let radiusMedium = CGFloat(Theme.Radius.md)
    static let radiusLarge = CGFloat(Theme.Radius.lg)

    static let pageInset = CGFloat(Theme.Space.xl)
    static let rowInset = CGFloat(Theme.Space.lg)
    static let rowPadding = CGFloat(Theme.Space.lg)
    static let sectionSpacing = CGFloat(Theme.Space.page)
    static let hairline = CGFloat(Theme.Size.border)
}

/// The desktop's type scale, at the desktop's own size.
///
/// The desktop writes every style at a 13 point base. The phone draws them
/// at that size too, everywhere, as the sidebar does: at a larger size a
/// phone on its side showed too little of anything. Sizes follow Dynamic
/// Type, so a reader who wants larger text gets it from the system.
enum Typeface {
    static var display: Font { font(Theme.TypeScale.display) }
    static var title: Font { font(Theme.TypeScale.heading) }
    static var body: Font { font(Theme.TypeScale.body) }
    static var bodyStrong: Font { font(Theme.TypeScale.bodyStrong) }
    static var secondary: Font { font(Theme.TypeScale.small) }
    static var secondaryStrong: Font { font(Theme.TypeScale.smallStrong) }
    static var micro: Font { font(Theme.TypeScale.caption) }
    static var mono: Font { font(Theme.TypeScale.code) }
    static var monoSmall: Font { font(Theme.TypeScale.codeSmall) }
    static var code: Font { font(Theme.TypeScale.code) }

    /// How wide one character of a monospaced style is drawn.
    static func characterWidth(_ style: TextStyleToken) -> CGFloat {
        let font = UIFont.monospacedSystemFont(
            ofSize: CGFloat(style.compactScaledPoints(scale: dynamicTypeScale)), weight: .regular)
        return ("0" as NSString).size(withAttributes: [.font: font]).width
    }

    /// A style at the desktop's own size. Scales `style.compactPoints`
    /// (13pt for body); ArchcarKit's tests pin this.
    static func compact(_ style: TextStyleToken) -> Font {
        fontFromScaledPoints(style, scaledPoints: style.compactScaledPoints(scale: dynamicTypeScale))
    }

    /// Every style is drawn compact; this is the name most of the app uses.
    static func font(_ style: TextStyleToken) -> Font {
        compact(style)
    }

    /// Dynamic Type's scale, from `UIFontMetrics`. ArchcarKit stays
    /// UIKit-free, so every caller above hands it this closure.
    private static func dynamicTypeScale(_ points: Double) -> Double {
        Double(UIFontMetrics.default.scaledValue(for: CGFloat(points)))
    }

    /// Builds the `Font` for an already Dynamic-Type-scaled point size.
    /// This must never recompute `scaledPoints` from `style`/`uiSize`:
    /// that recompute-and-discard is the bug this replaced, where the
    /// sidebar's Compact density silently got the regular interface's size
    /// because the old private `font(_:points:)` ignored its `points`.
    private static func fontFromScaledPoints(_ style: TextStyleToken, scaledPoints: Double) -> Font {
        let weight: Font.Weight = switch style.weight {
        case ..<450: .regular
        case ..<550: .medium
        case ..<650: .semibold
        default: .bold
        }
        return Font.system(
            size: CGFloat(scaledPoints),
            weight: weight,
            design: style.family == .sans ? .default : .monospaced)
    }
}

// MARK: - Surfaces

/// A panel: filled, hairline edge, desktop radius.
struct PanelBackground: ViewModifier {
    @Environment(\.palette) private var palette
    var fill: KeyPath<Palette, Color> = \.content
    var radius: CGFloat = Metrics.radiusSmall
    var border: KeyPath<Palette, Color> = \.border

    func body(content: Content) -> some View {
        content
            .background(palette[keyPath: fill], in: RoundedRectangle(cornerRadius: radius, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: radius, style: .continuous)
                    .strokeBorder(palette[keyPath: border], lineWidth: Metrics.hairline))
    }
}

extension View {
    func panel(
        fill: KeyPath<Palette, Color> = \.content,
        radius: CGFloat = Metrics.radiusSmall,
        border: KeyPath<Palette, Color> = \.border
    ) -> some View {
        modifier(PanelBackground(fill: fill, radius: radius, border: border))
    }

    /// Paints the window behind a screen and hides the system list chrome that
    /// would otherwise sit on top of it in its own colour.
    func archductorScreen() -> some View {
        modifier(ScreenBackground())
    }

    /// One rounded surface around a run of rows, so a list reads as a few calm
    /// groups instead of a stack of separate boxes.
    func rowGroup() -> some View {
        modifier(RowGroupBackground())
    }
}

struct RowGroupBackground: ViewModifier {
    func body(content: Content) -> some View {
        content
            .clipShape(RoundedRectangle(cornerRadius: Metrics.radiusLarge, style: .continuous))
            .panel(radius: Metrics.radiusLarge)
    }
}

/// The hairline between two rows of a group, inset to line up with their text.
struct RowDivider: View {
    @Environment(\.palette) private var palette
    var leading: CGFloat = Metrics.rowInset

    var body: some View {
        Rectangle()
            .fill(palette.border)
            .frame(height: Metrics.hairline)
            .padding(.leading, leading)
    }
}

/// The line under a bar, or between two.
///
/// Runs under the notch and to the screen's edge on a phone on its side, as
/// the surfaces either side of it do.
struct BarRule: View {
    @Environment(\.palette) private var palette

    var body: some View {
        Rectangle()
            .fill(palette.border)
            .frame(height: Metrics.hairline)
            .ignoresSafeArea(edges: .horizontal)
    }
}

/// Puts the keyboard away, whichever field has it.
@MainActor
enum Keyboard {
    static func dismiss() {
        UIApplication.shared.sendAction(
            #selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
    }
}

/// `Form` chrome in the app's colours.
///
/// Forms are kept as forms on the entry screens — pairing, commit, new
/// workspace — because the system's field behaviour (keyboard avoidance,
/// focus, AutoFill opt-outs) is worth more there than a bespoke layout. The
/// chrome is what gets replaced, not the control.
struct FormChrome: ViewModifier {
    @Environment(\.palette) private var palette

    func body(content: Content) -> some View {
        content
            .scrollContentBackground(.hidden)
            .background(palette.bg.ignoresSafeArea())
            .tint(palette.accent)
            .foregroundStyle(palette.text)
    }
}

/// A `Form` whose cells are the app's content surface.
///
/// Cell colour can only be set from inside the form, which is why this wraps
/// the content instead of being another modifier on the outside.
struct ThemedForm<Content: View>: View {
    @Environment(\.palette) private var palette
    @ViewBuilder let content: Content

    var body: some View {
        Form {
            Group { content }
                .listRowBackground(palette.content)
                .listRowSeparatorTint(palette.border)
        }
        .modifier(FormChrome())
    }
}

/// `ThemedForm` for the review panels that are plain lists.
struct ThemedList<Content: View>: View {
    @Environment(\.palette) private var palette
    @ViewBuilder let content: Content

    var body: some View {
        List {
            Group { content }
                .listRowBackground(palette.content)
                .listRowSeparatorTint(palette.border)
        }
        .modifier(FormChrome())
    }
}

struct ScreenBackground: ViewModifier {
    @Environment(\.palette) private var palette

    func body(content: Content) -> some View {
        content
            .scrollContentBackground(.hidden)
            // The tab bar is opaque here, not the system's translucent
            // material, so content scrolling under it is hidden rather than
            // dimmed. The margin is what keeps the last row reachable.
            .contentMargins(.bottom, 28, for: .scrollContent)
            .background(palette.bg.ignoresSafeArea())
    }
}

// MARK: - Components

/// The desktop's pill chip: tinted fill, no border, micro type.
struct TintChip: View {
    @Environment(\.palette) private var palette
    let text: String
    var systemImage: String?
    var kind: TintKind = .info

    var body: some View {
        let tint = palette.tint(kind)
        HStack(spacing: 3) {
            if let systemImage { Glyph(systemImage, size: ShellMetrics.iconSmall) }
            Text(text)
        }
        .font(Typeface.micro.weight(.medium))
        .foregroundStyle(tint.ink)
        .padding(.horizontal, 7)
        .padding(.vertical, 2)
        .background(tint.fill, in: Capsule())
    }
}

/// An accent-filled primary action. Used once per screen, the way the desktop
/// spends its accent.
struct AccentButtonStyle: ButtonStyle {
    @Environment(\.palette) private var palette
    @Environment(\.isEnabled) private var isEnabled
    var fillsWidth = false

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(Typeface.bodyStrong)
            .foregroundStyle(palette.accentOn)
            .frame(maxWidth: fillsWidth ? .infinity : nil)
            .padding(.horizontal, 14)
            .padding(.vertical, fillsWidth ? 13 : 8)
            .background(palette.accent, in: RoundedRectangle(cornerRadius: Metrics.radiusMedium, style: .continuous))
            .opacity(isEnabled ? (configuration.isPressed ? 0.82 : 1) : 0.4)
    }
}

/// A bordered, unfilled action — the desktop's default control.
struct QuietButtonStyle: ButtonStyle {
    @Environment(\.palette) private var palette
    @Environment(\.isEnabled) private var isEnabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(Typeface.body)
            .foregroundStyle(palette.text)
            .padding(.horizontal, 12)
            .padding(.vertical, 7)
            .background(
                configuration.isPressed ? palette.popover : palette.raised,
                in: RoundedRectangle(cornerRadius: Metrics.radiusMedium, style: .continuous)
            )
            .overlay(
                RoundedRectangle(cornerRadius: Metrics.radiusMedium, style: .continuous)
                    .strokeBorder(palette.border, lineWidth: Metrics.hairline)
            )
            .opacity(isEnabled ? 1 : 0.4)
    }
}

/// Press feedback for a tappable row.
struct RowButtonStyle: ButtonStyle {
    @Environment(\.palette) private var palette

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .background(configuration.isPressed ? palette.selected : .clear)
            .animation(.easeOut(duration: 0.12), value: configuration.isPressed)
    }
}

/// A row that starts something, sitting last in the group it adds to.
struct ActionRowLabel: View {
    @Environment(\.palette) private var palette
    let title: String
    let systemImage: String
    /// Where the text starts, to line up with the rows above.
    var textInset: CGFloat = 38

    var body: some View {
        HStack(spacing: 0) {
            Glyph(systemImage)
                .frame(width: textInset - Metrics.rowInset, alignment: .leading)
            Text(title)
            Spacer(minLength: 0)
        }
        .font(Typeface.body)
        .foregroundStyle(palette.textMuted)
        .padding(.horizontal, Metrics.rowInset)
        .padding(.vertical, Metrics.rowPadding)
        .contentShape(Rectangle())
    }
}

/// A segmented control in the app's own colours.
///
/// `.pickerStyle(.segmented)` cannot be tinted past its selected-capsule fill.
/// Selection is neutral here: the accent is kept for the screen's one action.
struct SegmentedControl<Value: Hashable>: View {
    @Environment(\.palette) private var palette
    let options: [(value: Value, label: String)]
    let selection: Value
    let select: (Value) -> Void
    @Namespace private var marks

    var body: some View {
        HStack(spacing: 2) {
            ForEach(options, id: \.value) { option in
                let isSelected = option.value == selection
                Button {
                    select(option.value)
                } label: {
                    Text(option.label)
                        .font(Typeface.secondary.weight(isSelected ? .semibold : .regular))
                        .foregroundStyle(isSelected ? palette.textStrong : palette.textMuted)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 8)
                        .background {
                            if isSelected {
                                SelectionMark(namespace: marks) {
                                    RoundedRectangle(cornerRadius: Metrics.radiusMedium, style: .continuous)
                                        .fill(palette.popover)
                                        .shadow(color: .black.opacity(0.12), radius: 2, y: 1)
                                }
                            }
                        }
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(isSelected ? .isSelected : [])
            }
        }
        .animation(Motion.change, value: selection)
        .padding(3)
        .background(
            palette.selected,
            in: RoundedRectangle(cornerRadius: Metrics.radiusLarge, style: .continuous))
    }
}

/// The status dot from the workspace rows, at the desktop's 8px.
struct StatusDot: View {
    @Environment(\.palette) private var palette
    let status: WorkspaceStatusKind
    var size: CGFloat = 8

    var body: some View {
        Circle()
            .fill(Color(components: status.color(in: palette)))
            .frame(width: size, height: size)
            .accessibilityLabel(status.label)
    }
}

/// A section heading: small, quiet, written the way the name is written.
struct SectionHeading: View {
    @Environment(\.palette) private var palette
    let text: String
    var trailing: String?

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            Text(text)
                .font(Typeface.secondaryStrong)
                .foregroundStyle(palette.textMuted)
            Spacer()
            if let trailing {
                Text(trailing)
                    .font(Typeface.micro)
                    .foregroundStyle(palette.textQuiet)
            }
        }
        .padding(.horizontal, Metrics.rowInset)
    }
}

/// The "showing last known state" marker used wherever a store is stale.
/// It says what is known: a real disconnect reads "not connected", while a
/// refresh that failed on a live connection shows the store's error instead.
/// Keeping one definition is what stops the chat, review and terminal
/// screens from inventing their own visual language for the same situation
/// the workspaces list already handles.
struct StaleBanner: View {
    @Environment(\.palette) private var palette
    var isDisconnected: Bool = true
    var cause: String? = nil

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: "wifi.slash")
            Text(StaleBannerCopy.text(isDisconnected: isDisconnected, cause: cause))
        }
        .font(Typeface.secondary)
        .foregroundStyle(palette.warning)
        .padding(.horizontal, 10)
        .padding(.vertical, 9)
        .frame(maxWidth: .infinity, alignment: .leading)
        .panel(fill: \.raised, radius: Metrics.radiusMedium)
    }
}

/// An empty state that does not hand the screen back to the system's styling.
struct EmptyStateView: View {
    @Environment(\.palette) private var palette
    let title: String
    let systemImage: String
    let detail: String
    /// The screen it stands in for. Opaque, because it can cover stale rows.
    var fill: KeyPath<Palette, Color> = \.bg
    var action: (label: String, run: () -> Void)?

    var body: some View {
        VStack(spacing: 10) {
            Glyph(systemImage, size: ShellMetrics.emptyIcon)
                .foregroundStyle(palette.textQuiet)
                .padding(.bottom, 4)
            Text(title)
                .font(Typeface.title)
                .foregroundStyle(palette.textStrong)
            Text(detail)
                .font(Typeface.body)
                .foregroundStyle(palette.textMuted)
                .multilineTextAlignment(.center)
                .frame(maxWidth: 280)
            if let action {
                Button(action.label, action: action.run)
                    .buttonStyle(QuietButtonStyle())
                    .padding(.top, 2)
            }
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(palette[keyPath: fill])
    }
}
