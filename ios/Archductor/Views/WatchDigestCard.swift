import ArchcarKit
import SwiftUI

/// A daemon-posted "[Archductor watch]" message, as a compact card rather than
/// the raw text the agent reads. Mirrors the desktop's `WatchCard`; the shapes
/// are parsed by `ArchductorWatchDigest`.
struct WatchDigestCard: View {
    @Environment(\.palette) private var palette
    let digest: ArchductorWatchDigest

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            header
            content
        }
        .padding(.horizontal, Metrics.rowInset)
        .padding(.vertical, 11)
        .frame(maxWidth: .infinity, alignment: .leading)
        .panel(fill: \.raised, radius: Metrics.radiusLarge)
        .accessibilityElement(children: .combine)
    }

    private var headline: (title: String, detail: String?) {
        switch digest {
        case .changes(let changes): ("Watch update", ArchductorWatchDigest.changeCount(changes.count))
        case .targets, .none: ("Targets changed", nil)
        case .text: ("Watch update", nil)
        }
    }

    private var header: some View {
        HStack(spacing: 6) {
            Image(systemName: "dot.radiowaves.left.and.right")
                .foregroundStyle(palette.textMuted)
            Text(headline.title)
                .font(Typeface.secondaryStrong)
                .foregroundStyle(palette.textStrong)
            if let detail = headline.detail {
                Text("· \(detail)")
                    .font(Typeface.secondary)
                    .foregroundStyle(palette.textMuted)
            }
        }
        .font(Typeface.secondary)
    }

    @ViewBuilder
    private var content: some View {
        switch digest {
        case .changes(let changes):
            VStack(alignment: .leading, spacing: 6) {
                ForEach(Array(changes.enumerated()), id: \.offset) { _, change in
                    changeLine(change)
                }
            }
        case .targets(let targets):
            VStack(alignment: .leading, spacing: 6) {
                ForEach(Array(targets.enumerated()), id: \.offset) { _, target in
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        dot(palette.textQuiet)
                        Text(target)
                            .font(Typeface.secondary)
                            .foregroundStyle(palette.text)
                    }
                }
            }
        case .none:
            Text("No longer monitoring anything.")
                .font(Typeface.secondary)
                .foregroundStyle(palette.textMuted)
        case .text(let text):
            Text(text)
                .font(Typeface.secondary)
                .foregroundStyle(palette.text)
                .textSelection(.enabled)
        }
    }

    private func changeLine(_ change: ArchductorWatchDigest.Change) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            dot(color(change.tone))
            // One run of text, so a long line wraps as a sentence.
            let workspace = Text(change.workspace)
                .font(Typeface.secondaryStrong).foregroundStyle(palette.textStrong)
            let chat = Text(" · \(change.title ?? "chat #\(change.threadID)") ")
                .foregroundStyle(palette.textMuted)
            let what = Text(change.what).foregroundStyle(palette.text)
            Text("\(workspace)\(chat)\(what)")
                .font(Typeface.secondary)
        }
    }

    private func dot(_ color: Color) -> some View {
        Circle()
            .fill(color)
            .frame(width: 7, height: 7)
            .alignmentGuide(.firstTextBaseline) { $0[.bottom] - 1 }
    }

    private func color(_ tone: ArchductorWatchDigest.Tone) -> Color {
        switch tone {
        case .warn: palette.warning
        case .bad: palette.danger
        case .done: palette.success
        case .muted: palette.textQuiet
        }
    }
}
