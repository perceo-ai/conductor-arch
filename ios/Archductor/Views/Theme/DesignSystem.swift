import ArchcarKit
import SwiftUI

/// The desktop's design tokens, named.
///
/// `Palette` is a string-keyed bag because it is generated from CSS. Views
/// should not carry `"--lc-surface-raised"` around, and a typo in one should
/// not silently render clear, so every token the phone uses is resolved here
/// once with a deliberate fallback.
extension Palette {
    private func color(_ name: String, fallback: Color) -> Color {
        color(name).map(Color.init(components:)) ?? fallback
    }

    // Surfaces, back to front. In dark each step is lighter than the last; in
    // light the page is grey and what sits on it is white. Views name the role,
    // so neither theme needs a special case.

    /// The window behind everything: list screens, forms, settings.
    var bg: Color { color("--el-0", fallback: .black) }
    /// The desktop's main content surface: a conversation, or a group of rows.
    var content: Color { color("--el-2", fallback: .black) }
    /// A control resting on content.
    var raised: Color { color("--el-3", fallback: .gray) }
    /// Floating above content, like the composer.
    var popover: Color { color("--el-4", fallback: .gray) }

    /// For a view that paints its own surface when the one behind should show.
    var clear: Color { .clear }

    /// Pressed or selected. Translucent, so it works on every surface.
    var selected: Color { color("--overlay-selected", fallback: .gray.opacity(0.2)) }

    var textStrong: Color { color("--fg-heading", fallback: .primary) }
    var text: Color { color("--fg-body", fallback: .primary) }
    var textMuted: Color { color("--fg-label", fallback: .secondary) }
    /// Below reading contrast on purpose: chevrons, timestamps, disabled glyphs.
    var textFaint: Color { color("--fg-faint", fallback: .secondary) }

    var accent: Color { color("--lc-accent", fallback: .orange) }
    var accentOn: Color { color("--lc-accent-fg", fallback: .white) }

    var border: Color { color("--edge-hairline", fallback: .gray.opacity(0.2)) }
    var borderStrong: Color { color("--edge-hairline-strong", fallback: .gray.opacity(0.3)) }

    var success: Color { color("--status-success", fallback: .green) }
    var warning: Color { color("--status-warning", fallback: .yellow) }
    var danger: Color { color("--status-error", fallback: .red) }

    /// The four tint pairs the desktop uses for chips and inline status.
    func tint(_ kind: TintKind) -> (fill: Color, ink: Color) {
        switch kind {
        case .positive: (color("--tint-pos", fallback: .green.opacity(0.14)), color("--tint-pos-fg", fallback: .green))
        case .negative: (color("--tint-neg", fallback: .red.opacity(0.14)), color("--tint-neg-fg", fallback: .red))
        case .warning: (color("--tint-warn", fallback: .yellow.opacity(0.14)), color("--tint-warn-fg", fallback: .yellow))
        case .info: (color("--tint-info", fallback: .white.opacity(0.07)), color("--tint-info-fg", fallback: .secondary))
        }
    }

    var codeSurface: Color { color("--code-surface", fallback: .black) }
    var codeText: Color { color("--code-fg", fallback: .primary) }
    var diffAdd: Color { color("--diff-add-accent", fallback: .green) }
    var diffDelete: Color { color("--diff-del-accent", fallback: .red) }
    var diffAddBackground: Color { color("--diff-add-bg", fallback: .green.opacity(0.1)) }
    var diffDeleteBackground: Color { color("--diff-del-bg", fallback: .red.opacity(0.1)) }
}

enum TintKind { case positive, negative, warning, info }

/// Radii off the desktop's `--r-*` scale, plus the phone's own insets.
enum Metrics {
    static let radiusSmall = token("--r-sm", fallback: 6)
    static let radiusMedium = token("--r-md", fallback: 8)
    static let radiusLarge = token("--r-lg", fallback: 12)

    static let pageInset: CGFloat = 16
    static let rowInset: CGFloat = 14
    static let rowPadding: CGFloat = 12
    static let sectionSpacing: CGFloat = 26
    static let hairline: CGFloat = 1

    /// The composer at rest is a pill. Its radius is half this height rather
    /// than `--r-pill`, so it keeps the same corner as it grows line by line.
    static let composerHeight: CGFloat = 48
    static let composerRadius = composerHeight / 2
    static let composerButton: CGFloat = 34

    private static func token(_ name: String, fallback: CGFloat) -> CGFloat {
        guard let raw = Theme.dark.raw(name), raw.hasSuffix("px"),
              let value = Double(raw.dropLast(2)) else { return fallback }
        return CGFloat(value)
    }
}

/// The type scale, built on the system text styles so it follows Dynamic Type.
///
/// The desktop's 13px base is uncomfortable at arm's length, so the steps are a
/// phone's; what carries over is the restraint: weight only for names and
/// titles, monospace only for things that are code.
enum Typeface {
    static let title = Font.headline
    static let body = Font.callout
    static let bodyStrong = Font.callout.weight(.medium)
    static let secondary = Font.footnote
    static let secondaryStrong = Font.footnote.weight(.semibold)
    static let micro = Font.caption
    static let mono = Font.system(.footnote, design: .monospaced)
    static let monoSmall = Font.system(.caption, design: .monospaced)
    static let code = Font.system(.footnote, design: .monospaced)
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
            if let systemImage { Image(systemName: systemImage).imageScale(.small) }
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
            Image(systemName: systemImage)
                .font(Typeface.secondary.weight(.medium))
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
                                RoundedRectangle(cornerRadius: Metrics.radiusMedium, style: .continuous)
                                    .fill(palette.popover)
                                    .shadow(color: .black.opacity(0.12), radius: 2, y: 1)
                            }
                        }
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(isSelected ? .isSelected : [])
            }
        }
        .padding(3)
        .background(
            palette.selected,
            in: RoundedRectangle(cornerRadius: Metrics.radiusLarge, style: .continuous))
    }
}

/// The status dot from the workspace rows, at the desktop's 8px.
struct StatusDot: View {
    let status: WorkspaceStatusKind
    var size: CGFloat = 8

    var body: some View {
        Circle()
            .fill(status.swiftUIColor)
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
                    .foregroundStyle(palette.textFaint)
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
            Image(systemName: systemImage)
                .font(.system(size: 30, weight: .light))
                .foregroundStyle(palette.textFaint)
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
