import SwiftUI

/// A row of named tabs, one selected: the side panel's and the Settings
/// page's. Scrolls sideways when they do not fit.
struct PanelTabStrip<Item: Hashable & Identifiable>: View {
    @Environment(\.palette) private var palette
    let items: [Item]
    let title: (Item) -> String
    @Binding var selection: Item
    @Namespace private var marks

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: ShellMetrics.hair) {
                ForEach(items) { item in
                    let selected = selection == item
                    Button {
                        selection = item
                    } label: {
                        Text(title(item))
                            .font(selected ? Typeface.secondaryStrong : Typeface.secondary)
                            .foregroundStyle(selected ? palette.textStrong : palette.textMuted)
                            .padding(.horizontal, ShellMetrics.gap)
                            .frame(height: ShellMetrics.sectionHeader)
                            .background {
                                if selected {
                                    SelectionMark(namespace: marks) {
                                        RoundedRectangle(cornerRadius: ShellMetrics.rowRadius, style: .continuous)
                                            .fill(palette.selected)
                                    }
                                }
                            }
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(selected ? .isSelected : [])
                }
            }
            .animation(Motion.change, value: selection)
            .padding(.horizontal, ShellMetrics.gap)
        }
        // On the scroll view, which would otherwise take all the height it
        // is offered.
        .frame(height: ShellMetrics.tabBar)
    }
}

/// A small heading over a block of a panel, with the block under it.
struct PanelSection<Content: View>: View {
    @Environment(\.palette) private var palette
    let title: String
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: ShellMetrics.gap) {
            Text(title)
                .font(Typeface.secondaryStrong)
                .foregroundStyle(palette.textMuted)
                .accessibilityAddTraits(.isHeader)
            content
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// A line of quiet explanation: an empty section, a hint, how an action went.
struct PanelNote: View {
    @Environment(\.palette) private var palette
    let text: String

    init(_ text: String) { self.text = text }

    var body: some View {
        Text(text)
            .font(Typeface.secondary)
            .foregroundStyle(palette.textMuted)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}
