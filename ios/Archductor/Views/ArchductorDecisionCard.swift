import ArchcarKit
import SwiftUI

/// What an Archductor asks the person to decide, one at a time under the
/// strip of what it watches. Its choices answer it at once; own words are
/// written in a sheet, as the answer or as a comment that leaves it open.
struct ArchductorDecisionCard: View {
    @Environment(\.palette) private var palette
    let decisions: [ArchductorDecision]
    let store: ArchductorsStore
    /// The decision paged to. The oldest shows when it is settled.
    @State private var shown: Int64?
    @State private var replying: ArchductorDecision?

    private var index: Int {
        decisions.firstIndex { $0.id == shown } ?? 0
    }

    var body: some View {
        if decisions.indices.contains(index) {
            card(decisions[index])
                .sheet(item: $replying) { DecisionReplySheet(decision: $0, store: store) }
        }
    }

    private func card(_ decision: ArchductorDecision) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                TintChip(text: "Your decision", systemImage: "questionmark.circle", kind: .warning)
                Spacer(minLength: 0)
                if decisions.count > 1 {
                    Button("\(index + 1) of \(decisions.count)") {
                        shown = decisions[(index + 1) % decisions.count].id
                    }
                    .font(Typeface.micro)
                    .foregroundStyle(palette.textMuted)
                    .accessibilityHint("Shows the next decision")
                }
            }
            Text(decision.question)
                .font(Typeface.secondary.weight(.semibold))
                .foregroundStyle(palette.textStrong)
                .fixedSize(horizontal: false, vertical: true)
            if let detail = decision.detail {
                Text(detail)
                    .font(Typeface.secondary)
                    .foregroundStyle(palette.textMuted)
                    .lineLimit(3)
            }
            ForEach(decision.options, id: \.self) { option in
                Button {
                    send(decision, .answer(option))
                } label: {
                    Text(option).frame(maxWidth: .infinity, alignment: .leading)
                }
                .buttonStyle(QuietButtonStyle())
            }
            HStack(spacing: 8) {
                Button("Reply…") { replying = decision }
                    .buttonStyle(QuietButtonStyle())
                    .accessibilityIdentifier("decision-reply")
                Button("Ignore") { send(decision, .ignore) }
                    .buttonStyle(QuietButtonStyle())
                    .accessibilityHint("Closes it without an answer")
            }
        }
        .disabled(store.isMutating)
        .padding(.horizontal, Metrics.pageInset)
        .padding(.vertical, 10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(palette.raised)
        .overlay(alignment: .bottom) {
            Rectangle().fill(palette.border).frame(height: Metrics.hairline)
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("archductor-decision")
    }

    private func send(_ decision: ArchductorDecision, _ reply: DecisionReply) {
        Task { await store.reply(to: decision.id, reply) }
    }
}

/// The whole question, and room to write.
private struct DecisionReplySheet: View {
    @Environment(\.palette) private var palette
    @Environment(\.dismiss) private var dismiss
    let decision: ArchductorDecision
    let store: ArchductorsStore
    @State private var text = ""

    private var words: String {
        text.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    var body: some View {
        NavigationStack {
            ThemedForm {
                Section {
                    Text(decision.question)
                        .font(Typeface.title)
                        .foregroundStyle(palette.textStrong)
                    if let detail = decision.detail {
                        Text(detail)
                            .font(Typeface.secondary)
                            .foregroundStyle(palette.textMuted)
                            .textSelection(.enabled)
                    }
                }
                Section {
                    TextField("In your own words", text: $text, axis: .vertical)
                        .lineLimit(3...8)
                        .accessibilityIdentifier("decision-text")
                    Button("Answer") { send(.answer(words)) }
                    Button("Comment") { send(.comment(words)) }
                } footer: {
                    Text(store.lastError ?? "An answer settles it. A comment keeps it open.")
                        .foregroundStyle(store.lastError == nil ? palette.textQuiet : palette.danger)
                }
                .disabled(store.isMutating)
            }
            .navigationTitle("Your decision")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
            }
        }
    }

    private func send(_ reply: DecisionReply) {
        guard !words.isEmpty else { return }
        Task {
            // Kept open when it did not go through, with what was written.
            if await store.reply(to: decision.id, reply) { dismiss() }
        }
    }
}
