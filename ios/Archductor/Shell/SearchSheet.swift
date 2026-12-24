import ArchcarKit
import SwiftUI

/// Search: one field over pages, workspaces and Archductors, and a tap to go.
/// The phone's cut of the desktop's palette, which also runs commands and
/// finds files.
struct SearchSheet: View {
    @Environment(AppModel.self) private var model
    @Environment(ShellState.self) private var shell
    @Environment(\.palette) private var palette
    @Environment(\.dismiss) private var dismiss
    @State private var query = ""
    @FocusState private var focused: Bool

    private var entries: [QuickSearch.Entry] {
        QuickSearch.entries(
            matching: query,
            workspaces: model.workspaces?.workspaces ?? [],
            archductors: model.archductors?.archductors ?? [])
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: ShellMetrics.gap) {
                AppIcon.search.image
                    .font(.system(size: ShellMetrics.icon))
                    .foregroundStyle(palette.textMuted)
                TextField(
                    QuickSearch.placeholder, text: $query,
                    prompt: Text(QuickSearch.placeholder).foregroundStyle(palette.textMuted))
                    .font(Typeface.body)
                    .foregroundStyle(palette.textStrong)
                    .tint(palette.accent)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .submitLabel(.go)
                    .focused($focused)
                    .onSubmit { if let first = entries.first { go(first) } }
                    .accessibilityIdentifier("search-field")
                Button("Cancel") { dismiss() }
                    .font(Typeface.secondary)
                    .tint(palette.textMuted)
            }
            .padding(.horizontal, ShellMetrics.gap)
            .frame(height: ShellMetrics.row + ShellMetrics.gap)
            Rectangle().fill(palette.border).frame(height: ShellMetrics.border)

            // Read once for the list. Not named `entries`: the field's submit
            // closure above reads the property, and a local of that name
            // declared after it is an error on older compilers.
            let found = entries
            if found.isEmpty {
                Text(QuickSearch.empty)
                    .font(Typeface.secondary)
                    .foregroundStyle(palette.textMuted)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach(found) { entry in
                            Button {
                                go(entry)
                            } label: {
                                HStack(spacing: ShellMetrics.gap) {
                                    Text(entry.title)
                                        .font(Typeface.body)
                                        .foregroundStyle(palette.textStrong)
                                    Spacer(minLength: ShellMetrics.gap)
                                    Text(entry.hint)
                                        .font(Typeface.micro)
                                        .foregroundStyle(palette.textQuiet)
                                }
                                .lineLimit(1)
                                .padding(.horizontal, ShellMetrics.gap)
                                .frame(height: ShellMetrics.row)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .accessibilityIdentifier("search-result")
                        }
                    }
                }
            }
        }
        .background(palette.popover.ignoresSafeArea())
        .onAppear { focused = true }
    }

    private func go(_ entry: QuickSearch.Entry) {
        switch entry.target {
        case .page(.dashboard): shell.route = .dashboard
        case .page(.attention): shell.route = .attention
        case .page(.history): shell.route = .history
        case .page(.settings): shell.route = .settings
        case .workspace(let id): shell.route = .workspace(id: id)
        case .archductor(let id): shell.route = .archductor(id: id)
        }
        dismiss()
    }
}
