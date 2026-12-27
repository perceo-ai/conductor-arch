import ArchcarKit
import SwiftUI

/// One ranked list of what needs you, across every workspace.
///
/// The daemon ranks and orders it; this view only groups the given order into
/// the three shared tiers and never sorts.
struct AttentionView: View {
    @Environment(AppModel.self) private var model
    @Environment(ShellState.self) private var shell
    @Environment(\.palette) private var palette

    private var queue: AttentionQueue? { model.attention?.queue }
    private var loadError: String? { model.attention?.loadError }

    var body: some View {
        NavigationStack {
            Group {
                if model.session == nil {
                    EmptyStateView(
                        title: "Not connected", systemImage: "wifi.slash",
                        detail: "Add a machine from Settings.")
                } else {
                    content
                }
            }
            .archductorScreen()
            .navigationTitle("Attention")
            .navigationBarTitleDisplayMode(.inline)
        }
        // Keyed on the store, which is new for each daemon switched to; it
        // follows a reconnect of the same session itself.
        .task(id: model.attention.map(ObjectIdentifier.init)) { await model.attention?.observeConnections() }
    }

    @ViewBuilder
    private var content: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: Metrics.sectionSpacing) {
                if let queue {
                    ForEach(Array(AttentionTier.sections(of: queue.items).enumerated()), id: \.offset) { _, section in
                        VStack(alignment: .leading, spacing: 8) {
                            SectionHeading(text: section.tier.title)
                            VStack(spacing: 0) {
                                ForEach(Array(section.items.enumerated()), id: \.offset) { index, item in
                                    if index > 0 { RowDivider(leading: Self.textInset) }
                                    row(item)
                                }
                            }
                            .rowGroup()
                        }
                    }
                    if let date = queue.generatedDate {
                        Text("As of \(Self.asOf(date))")
                            .font(Typeface.micro)
                            .foregroundStyle(palette.textQuiet)
                            .frame(maxWidth: .infinity)
                    }
                }
                if let loadError {
                    Text(loadError)
                        .font(Typeface.secondary)
                        .foregroundStyle(palette.danger)
                }
            }
            .padding(.horizontal, Metrics.pageInset)
            .padding(.vertical, 8)
            .keepsScroll("attention", in: shell.scroll)
        }
        .refreshable { await model.attention?.refresh() }
        .overlay {
            if let queue, queue.items.isEmpty, loadError == nil {
                EmptyStateView(
                    title: "Nothing needs you", systemImage: "checkmark.circle",
                    detail: "Every workspace is quiet.")
            } else if queue == nil, loadError == nil {
                PatientSpinner()
            }
        }
    }

    private func workspace(for item: AttentionItem) -> WorkspaceSummary? {
        item.openableWorkspace(in: model.workspaces?.workspaces ?? [])
    }

    /// The time alone reads wrong once the queue is from another day.
    private static func asOf(_ date: Date) -> String {
        if Calendar.current.isDateInToday(date) {
            return date.formatted(date: .omitted, time: .shortened)
        }
        return date.formatted(date: .abbreviated, time: .shortened)
    }

    @ViewBuilder
    private func row(_ item: AttentionItem) -> some View {
        // A background task with no workspace carries the repository name in
        // `workspace`, which is not one. Such a row is shown but goes nowhere.
        let target = workspace(for: item)
        Button {
            guard let target else { return }
            shell.open(workspace: target, threadID: item.threadID)
        } label: {
            HStack(alignment: .firstTextBaseline, spacing: Self.iconSpacing) {
                Image(systemName: Self.icon(item.kind))
                    .font(Typeface.body)
                    .foregroundStyle(
                        AttentionTier.of(rank: item.rank) == .needsYouNow
                            ? palette.warning : palette.textMuted)
                    .frame(width: Self.iconWidth)
                VStack(alignment: .leading, spacing: 3) {
                    Text(item.headline)
                        .font(Typeface.bodyStrong)
                        .foregroundStyle(palette.textStrong)
                    if let detail = item.detail {
                        Text(detail)
                            .font(Typeface.secondary)
                            .foregroundStyle(palette.textMuted)
                    }
                    Text(item.workspace)
                        .font(Typeface.monoSmall)
                        .foregroundStyle(palette.textMuted)
                        .lineLimit(1)
                }
                .multilineTextAlignment(.leading)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, Metrics.rowInset)
            .padding(.vertical, Metrics.rowPadding)
            .contentShape(Rectangle())
        }
        .buttonStyle(RowButtonStyle())
        .disabled(target == nil)
    }

    private static let iconWidth: CGFloat = 20
    private static let iconSpacing: CGFloat = 12
    private static let textInset = Metrics.rowInset + iconWidth + iconSpacing

    private static func icon(_ kind: AttentionKind) -> String {
        switch kind {
        case .agentAsked: "questionmark.circle"
        case .sessionFailed, .checksFailed: "xmark.circle"
        case .stalled: "exclamationmark.circle"
        case .taskFinished: "checkmark.circle"
        case .prOpen: "arrow.triangle.pull"
        case .diffReady: "plusminus.circle"
        case .idle: "circle.dotted"
        case .unknown: "circle"
        }
    }
}
