import Foundation

/// Splits agent prose into the blocks a chat transcript draws differently.
///
/// Foundation's `AttributedString(markdown:)` handles inline marks well but
/// flattens block structure, so a reply with a code fence or a list renders as
/// one paragraph with stray punctuation. This does the block half only; inline
/// marks stay in the text for the view to hand to Foundation.
public enum MarkdownBlock: Equatable, Sendable {
    case paragraph(String)
    case heading(level: Int, text: String)
    /// `marker` is what the reader sees: a bullet, or the number as written.
    case listItem(marker: String, depth: Int, text: String)
    case quote(String)
    case code(language: String, text: String)
    /// Kept as written. Columns do not fit a phone, so the view scrolls it.
    case table(String)
    case rule

    public static func parse(_ source: String) -> [MarkdownBlock] {
        var blocks: [MarkdownBlock] = []
        var paragraph: [String] = []
        var quote: [String] = []
        var table: [String] = []

        func flush() {
            if !paragraph.isEmpty { blocks.append(.paragraph(paragraph.joined(separator: "\n"))) }
            if !quote.isEmpty { blocks.append(.quote(quote.joined(separator: "\n"))) }
            if !table.isEmpty { blocks.append(.table(table.joined(separator: "\n"))) }
            paragraph = []
            quote = []
            table = []
        }

        let lines = source.replacingOccurrences(of: "\r\n", with: "\n").components(separatedBy: "\n")
        var index = 0
        while index < lines.count {
            let line = lines[index]
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            index += 1

            if let fence = Fence(opening: trimmed) {
                flush()
                let indent = line.prefix(while: { $0 == " " }).count
                var code: [String] = []
                // An unterminated fence runs to the end, as it does in every
                // other renderer: a reply cut short still shows its code.
                while index < lines.count, !fence.isClosed(by: lines[index]) {
                    let leading = lines[index].prefix(while: { $0 == " " }).count
                    code.append(String(lines[index].dropFirst(min(indent, leading))))
                    index += 1
                }
                index += 1
                blocks.append(.code(language: fence.language, text: code.joined(separator: "\n")))
                continue
            }

            if trimmed.isEmpty {
                flush()
            } else if let heading = heading(trimmed) {
                flush()
                blocks.append(heading)
            } else if isRule(trimmed) {
                flush()
                blocks.append(.rule)
            } else if trimmed.hasPrefix(">") {
                if quote.isEmpty { flush() }
                quote.append(trimmed.dropFirst().trimmingCharacters(in: .whitespaces))
            } else if trimmed.hasPrefix("|") {
                if table.isEmpty { flush() }
                table.append(trimmed)
            } else if let item = listItem(line) {
                flush()
                blocks.append(item)
            } else if paragraph.isEmpty, quote.isEmpty, table.isEmpty,
                      line.hasPrefix("  "), case .listItem(let marker, let depth, let text)? = blocks.last,
                      index >= 2, !lines[index - 2].trimmingCharacters(in: .whitespaces).isEmpty {
                // A wrapped list item: indented, with no blank line before it.
                blocks[blocks.count - 1] = .listItem(
                    marker: marker, depth: depth, text: text + "\n" + trimmed)
            } else {
                if paragraph.isEmpty { flush() }
                paragraph.append(trimmed)
            }
        }
        flush()
        return blocks
    }

    private struct Fence {
        let marker: String
        let language: String

        init?(opening trimmed: String) {
            guard let character = trimmed.first, character == "`" || character == "~" else { return nil }
            let run = trimmed.prefix(while: { $0 == character })
            let info = trimmed.dropFirst(run.count)
            // "```inline```" on one line is a code span, not a fence.
            guard run.count >= 3, !info.contains("`") else { return nil }
            marker = String(run)
            language = info.split(separator: " ").first.map(String.init) ?? ""
        }

        func isClosed(by line: String) -> Bool {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            return trimmed.hasPrefix(marker) && trimmed.allSatisfy { $0 == marker.first }
        }
    }

    private static func heading(_ trimmed: String) -> MarkdownBlock? {
        let level = trimmed.prefix(while: { $0 == "#" }).count
        guard (1...6).contains(level) else { return nil }
        let rest = trimmed.dropFirst(level)
        // "#311" is a pull request, not a heading.
        guard rest.first == " " else { return nil }
        return .heading(level: level, text: rest.trimmingCharacters(in: .whitespaces))
    }

    private static func isRule(_ trimmed: String) -> Bool {
        guard trimmed.count >= 3, let first = trimmed.first, "-*_".contains(first) else { return false }
        return trimmed.allSatisfy { $0 == first }
    }

    private static func listItem(_ line: String) -> MarkdownBlock? {
        let indent = line.prefix(while: { $0 == " " || $0 == "\t" })
        let depth = min(indent.reduce(0) { $0 + ($1 == "\t" ? 2 : 1) } / 2, 4)
        let body = line.dropFirst(indent.count)

        if let first = body.first, "-*+".contains(first), body.dropFirst().first == " " {
            let text = body.dropFirst(2).trimmingCharacters(in: .whitespaces)
            if text.hasPrefix("[ ] ") {
                return .listItem(marker: "☐", depth: depth, text: String(text.dropFirst(4)))
            }
            if text.lowercased().hasPrefix("[x] ") {
                return .listItem(marker: "☑", depth: depth, text: String(text.dropFirst(4)))
            }
            return .listItem(marker: "•", depth: depth, text: text)
        }

        let digits = body.prefix(while: { $0.isASCII && $0.isNumber })
        let rest = body.dropFirst(digits.count)
        guard (1...3).contains(digits.count), let delimiter = rest.first, ".)".contains(delimiter),
              rest.dropFirst().first == " " else { return nil }
        return .listItem(
            marker: "\(digits).", depth: depth,
            text: rest.dropFirst(2).trimmingCharacters(in: .whitespaces))
    }
}
