import ArchcarKit
import SwiftUI

/// The card above the composer of a chat that a usage limit stopped or whose
/// turn was cut off. The buttons sit under the words: a phone has no room for
/// them beside.
struct ChatStopCardView: View {
    @Environment(\.palette) private var palette
    let card: ChatStopCard
    let busy: Bool
    let act: (ChatStopCard.Action) -> Void

    var body: some View {
        let tint = palette.tint(.info)
        VStack(alignment: .leading, spacing: ShellMetrics.gap) {
            HStack(alignment: .top, spacing: ShellMetrics.gap) {
                (card.isLimit ? AppIcon.usage : AppIcon.attention).image
                    .foregroundStyle(tint.ink)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: ShellMetrics.hair) {
                    Text(card.title)
                        .font(Typeface.bodyStrong)
                        .foregroundStyle(palette.textStrong)
                    ForEach(card.lines, id: \.self) { line in
                        Text(line)
                            .font(Typeface.secondary)
                            .foregroundStyle(palette.text)
                    }
                }
                .fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: 0)
            }
            .accessibilityElement(children: .combine)
            if !card.offers.isEmpty {
                // Under each other when large text leaves no room beside.
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: ShellMetrics.gap) { buttons }
                    VStack(alignment: .leading, spacing: ShellMetrics.gap) { buttons }
                }
                .disabled(busy)
            }
        }
        .padding(Metrics.rowInset)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(tint.fill, in: RoundedRectangle(cornerRadius: Metrics.radiusLarge, style: .continuous))
        .accessibilityIdentifier("chat-stop-card")
    }

    private var buttons: some View {
        ForEach(card.offers) { offer in
            if offer.isMain {
                button(offer).buttonStyle(AccentButtonStyle())
            } else {
                button(offer).buttonStyle(QuietButtonStyle())
            }
        }
    }

    private func button(_ offer: ChatStopCard.Offer) -> some View {
        Button(offer.label) { act(offer.action) }
    }
}
