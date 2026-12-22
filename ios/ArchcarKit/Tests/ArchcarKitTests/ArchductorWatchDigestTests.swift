import Foundation
import Testing

@testable import ArchcarKit

// Fixtures copy crates/core/src/archductors.rs `digest_message` and
// `targets_changed_message` output verbatim, the same as
// desktop/src/lib/archductorWatch.test.ts.
private let digest = [
    "[Archductor watch] Your monitored chats changed:",
    #"- remote-listener · chat "Fix listener drop" (#11) is waiting for input"#,
    #"- changes-count · chat "Count parity" (#12) finished its turn"#,
    "- berlin · chat (#3) looks stalled (no progress for 10+ min, in Bash)",
    #"- berlin · chat "say "hi" (#2) first" (#4) failed"#,
    "Read what happened (`archductor chat <workspace> --thread <id> --tail 3`), act if something needs nudging, and tell me briefly what matters.",
].joined(separator: "\n")

@Test func watchDigestIsNilForAnythingThatIsNotAWatchMessage() {
    #expect(ArchductorWatchDigest.parse("Keep the release lanes moving.") == nil)
    #expect(ArchductorWatchDigest.parse("Not [Archductor watch] at the start") == nil)
    #expect(ArchductorWatchDigest.isWatchMessage("  [Archductor watch] x"))
    #expect(!ArchductorWatchDigest.isWatchMessage("hello"))
}

@Test func watchDigestReadsOneChangePerLineWithItsTone() {
    #expect(ArchductorWatchDigest.parse(digest) == .changes([
        .init(workspace: "remote-listener", title: "Fix listener drop", threadID: 11,
              what: "is waiting for input", tone: .warn),
        .init(workspace: "changes-count", title: "Count parity", threadID: 12,
              what: "finished its turn", tone: .done),
        .init(workspace: "berlin", title: nil, threadID: 3,
              what: "looks stalled (no progress for 10+ min, in Bash)", tone: .bad),
        // Greedy title: the anchor is the last `" (#<id>) `.
        .init(workspace: "berlin", title: #"say "hi" (#2) first"#, threadID: 4, what: "failed", tone: .bad),
    ]))
}

@Test func watchDigestToleratesCRLF() {
    let crlf = digest.replacingOccurrences(of: "\n", with: "\r\n")
    guard case .changes(let changes) = ArchductorWatchDigest.parse(crlf) else {
        Issue.record("expected .changes")
        return
    }
    #expect(changes.count == 4)
    #expect(changes[0].what == "is waiting for input")
}

@Test func watchDigestReadsATargetListChange() {
    let message = [
        "[Archductor watch] Your targets changed. You now monitor:",
        "- workspace berlin (all chats)",
        #"- chat "Count parity" (#12) in workspace changes-count"#,
        "Take a quick look at their current state and tell me briefly where each stands.",
    ].joined(separator: "\n")
    #expect(ArchductorWatchDigest.parse(message) == .targets([
        "workspace berlin (all chats)",
        #"chat "Count parity" (#12) in workspace changes-count"#,
    ]))
}

@Test func watchDigestReadsNoLongerMonitoring() {
    #expect(ArchductorWatchDigest.parse("[Archductor watch] You are no longer monitoring anything.") == ArchductorWatchDigest.none)
}

@Test func watchDigestFallsBackToTextForAnUnknownShape() {
    #expect(ArchductorWatchDigest.parse("[Archductor watch] Something new happened.") == .text("Something new happened."))
    // A digest whose bullets are all unreadable is text, not an empty card.
    #expect(ArchductorWatchDigest.parse("[Archductor watch] Your monitored chats changed:\n- garbled")
        == .text("Your monitored chats changed:"))
    #expect(ArchductorWatchDigest.parse("[Archductor watch]") == .text("[Archductor watch]"))
}

@Test func watchToneAndChangeCount() {
    #expect(ArchductorWatchDigest.tone("is waiting for input") == .warn)
    #expect(ArchductorWatchDigest.tone("failed") == .bad)
    #expect(ArchductorWatchDigest.tone("finished its turn") == .done)
    #expect(ArchductorWatchDigest.tone("idle") == .muted)
    #expect(ArchductorWatchDigest.changeCount(1) == "1 change")
    #expect(ArchductorWatchDigest.changeCount(2) == "2 changes")
}
