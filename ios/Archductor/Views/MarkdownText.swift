import ArchcarKit
import SwiftUI

/// An agent's reply, set as prose on the page rather than inside a bubble.
struct MarkdownText: View {
    @Environment(\.palette) private var palette
    let source: String

    var body: some View {
        let blocks = MarkdownBlock.parse(source)
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(blocks.enumerated()), id: \.offset) { index, block in
                view(for: block)
                    .padding(.top, index == 0 ? 0 : gap(before: block, after: blocks[index - 1]))
            }
        }
        .font(Typeface.body)
        .foregroundStyle(palette.text)
        .textSelection(.enabled)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder
    private func view(for block: MarkdownBlock) -> some View {
        switch block {
        case .paragraph(let text):
            prose(text)
        case .heading(let level, let text):
            prose(text)
                .font(level <= 2 ? Font.title3.weight(.semibold) : Typeface.title)
                .foregroundStyle(palette.textStrong)
                .accessibilityAddTraits(.isHeader)
        case .listItem(let marker, let depth, let text):
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(marker)
                    .monospacedDigit()
                    .foregroundStyle(palette.textMuted)
                prose(text)
            }
            .padding(.leading, CGFloat(depth) * 18 + 2)
        case .quote(let text):
            prose(text)
                .foregroundStyle(palette.textMuted)
                .padding(.leading, 12)
                .overlay(alignment: .leading) {
                    Capsule().fill(palette.borderStrong).frame(width: 3)
                }
        case .code(let language, let text):
            CodeBlock(language: language, text: text)
        case .table(let text):
            CodeBlock(language: "", text: text)
        case .rule:
            Rectangle().fill(palette.border).frame(height: Metrics.hairline)
        }
    }

    private func prose(_ text: String) -> some View {
        Text(inline(text))
            .lineSpacing(4)
            .fixedSize(horizontal: false, vertical: true)
    }

    /// Items of one list sit together; a heading opens a new thought.
    private func gap(before block: MarkdownBlock, after previous: MarkdownBlock) -> CGFloat {
        if case .listItem = block, case .listItem = previous { return 7 }
        if case .heading = block { return 22 }
        if case .heading = previous { return 8 }
        return 14
    }

    private func inline(_ text: String) -> AttributedString {
        guard var styled = try? AttributedString(
            markdown: text,
            options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace))
        else { return AttributedString(text) }
        for run in styled.runs {
            if run.inlinePresentationIntent?.contains(.code) == true {
                styled[run.range].font = Typeface.code
                styled[run.range].foregroundColor = palette.textStrong
                styled[run.range].backgroundColor = palette.selected
            } else if run.link != nil {
                styled[run.range].foregroundColor = palette.accent
                styled[run.range].underlineStyle = .single
            } else if run.inlinePresentationIntent?.contains(.stronglyEmphasized) == true {
                styled[run.range].foregroundColor = palette.textStrong
            }
        }
        return styled
    }
}

/// Code scrolls sideways instead of wrapping, like the diff viewer.
struct CodeBlock: View {
    @Environment(\.palette) private var palette
    let language: String
    let text: String

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if !language.isEmpty {
                Text(language)
                    .font(Typeface.micro)
                    .foregroundStyle(palette.textMuted)
                    .padding(.horizontal, 14)
                    .padding(.top, 10)
            }
            ScrollView(.horizontal, showsIndicators: false) {
                Text(text)
                    .font(Typeface.code)
                    .lineSpacing(4)
                    .foregroundStyle(palette.codeText)
                    .fixedSize()
                    .padding(.horizontal, 14)
                    .padding(.top, language.isEmpty ? 12 : 8)
                    .padding(.bottom, 12)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .panel(fill: \.codeSurface, radius: Metrics.radiusLarge)
    }
}
