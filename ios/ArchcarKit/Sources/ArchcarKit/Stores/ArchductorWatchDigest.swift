import Foundation

/// A daemon-posted "[Archductor watch]" message, parsed.
///
/// The daemon queues these into an Archductor's chat when what it watches
/// changes (`crates/core/src/archductors.rs` `digest_message` and
/// `targets_changed_message`). They arrive as ordinary user messages; this
/// parses them so the timeline can show a compact card instead of the raw
/// text. A port of `desktop/src/lib/archductorWatch.ts`: anything it does not
/// recognise falls back to plain text.
public enum ArchductorWatchDigest: Equatable, Sendable {
    /// Monitored chats changed state.
    case changes([Change])
    /// The target list changed; the new list as the daemon labelled it.
    case targets([String])
    /// The target list is now empty.
    case none
    /// A watch message in a shape this build does not know: shown as text.
    case text(String)

    public enum Tone: Equatable, Sendable { case warn, bad, done, muted }

    public struct Change: Equatable, Sendable {
        public let workspace: String
        /// The chat's title, when the daemon knew one.
        public let title: String?
        public let threadID: Int64
        /// What happened, as the daemon phrased it: "is waiting for input".
        public let what: String
        public let tone: Tone

        public init(workspace: String, title: String?, threadID: Int64, what: String, tone: Tone) {
            self.workspace = workspace
            self.title = title
            self.threadID = threadID
            self.what = what
            self.tone = tone
        }
    }

    public static let prefix = "[Archductor watch]"

    // "- berlin · chat "Fix the parser" (#12) is waiting for input"
    // The title is optional, and greedy so a title holding a quote still
    // parses: the anchor is the last `" (#<id>) ` in the line.
    static let changeLinePattern = #"^- (.+?) · chat(?: "(.*)")? \(#(\d+)\) (.+)$"#

    public static func tone(_ what: String) -> Tone {
        let text = what.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if text.hasPrefix("is waiting for input") { return .warn }
        if text.hasPrefix("looks stalled") || text.hasPrefix("failed") { return .bad }
        if text.hasPrefix("finished") { return .done }
        return .muted
    }

    public static func isWatchMessage(_ body: String) -> Bool {
        body.drop(while: { $0.isWhitespace }).hasPrefix(prefix)
    }

    /// "1 change" / "3 changes".
    public static func changeCount(_ count: Int) -> String {
        "\(count) \(count == 1 ? "change" : "changes")"
    }

    /// Parses a watch message, or nil when `body` is not one.
    public static func parse(_ body: String) -> ArchductorWatchDigest? {
        let text = body.trimmingCharacters(in: .whitespacesAndNewlines)
        guard text.hasPrefix(prefix) else { return nil }
        // `components(separatedBy:)` splits "\r\n" too (it works on UTF-16,
        // where Swift's Character split would keep "\r\n" as one character).
        let lines = text.components(separatedBy: "\n").map { line in
            line.hasSuffix("\r") ? String(line.dropLast()) : line
        }
        let head = String(lines[0].dropFirst(prefix.count))
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let bullets = lines.dropFirst().filter { $0.hasPrefix("- ") }

        if head.range(of: "no longer monitoring", options: .caseInsensitive) != nil {
            return ArchductorWatchDigest.none
        }

        if head.range(of: "targets changed", options: .caseInsensitive) != nil {
            if bullets.isEmpty { return .text(head.isEmpty ? text : head) }
            return .targets(bullets.map {
                String($0.dropFirst(2)).trimmingCharacters(in: .whitespacesAndNewlines)
            })
        }

        guard let pattern = try? NSRegularExpression(pattern: changeLinePattern) else {
            return .text(head.isEmpty ? text : head)
        }
        var changes: [Change] = []
        for bullet in bullets {
            let line = bullet.trimmingCharacters(in: .whitespacesAndNewlines)
            let whole = NSRange(line.startIndex..., in: line)
            guard let match = pattern.firstMatch(in: line, range: whole) else { continue }
            func group(_ index: Int) -> String? {
                Range(match.range(at: index), in: line).map { String(line[$0]) }
            }
            guard let workspace = group(1), let id = group(3).flatMap({ Int64($0) }),
                  let what = group(4) else { continue }
            let title = group(2).flatMap { $0.isEmpty ? nil : $0 }
            changes.append(Change(
                workspace: workspace, title: title, threadID: id, what: what, tone: tone(what)))
        }
        if !changes.isEmpty { return .changes(changes) }
        return .text(head.isEmpty ? text : head)
    }
}
