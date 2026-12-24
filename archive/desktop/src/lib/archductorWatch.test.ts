import { describe, expect, it } from "vitest";
import { changeCount, isWatchMessage, parseWatchDigest, watchTone } from "./archductorWatch";

// Fixtures copy crates/core/src/archductors.rs `digest_message` and
// `targets_changed_message` output verbatim.
const DIGEST = [
  "[Archductor watch] Your monitored chats changed:",
  '- remote-listener · chat "Fix listener drop" (#11) is waiting for input',
  '- changes-count · chat "Count parity" (#12) finished its turn',
  "- berlin · chat (#3) looks stalled (no progress for 10+ min, in Bash)",
  '- berlin · chat "say "hi" (#2) first" (#4) failed',
  "Read what happened (`archductor chat <workspace> --thread <id> --tail 3`), act if something needs nudging, and tell me briefly what matters.",
].join("\n");

describe("parseWatchDigest", () => {
  it("is null for anything that is not a watch message", () => {
    expect(parseWatchDigest("Keep the release lanes moving.")).toBeNull();
    expect(parseWatchDigest("Not [Archductor watch] at the start")).toBeNull();
    expect(isWatchMessage("  [Archductor watch] x")).toBe(true);
  });

  it("reads one change per line, with what happened and its tone", () => {
    const digest = parseWatchDigest(DIGEST);
    expect(digest?.kind).toBe("changes");
    if (digest?.kind !== "changes") return;
    expect(digest.changes).toEqual([
      { workspace: "remote-listener", title: "Fix listener drop", threadId: 11, what: "is waiting for input", tone: "warn" },
      { workspace: "changes-count", title: "Count parity", threadId: 12, what: "finished its turn", tone: "done" },
      {
        workspace: "berlin",
        title: undefined,
        threadId: 3,
        what: "looks stalled (no progress for 10+ min, in Bash)",
        tone: "bad",
      },
      { workspace: "berlin", title: 'say "hi" (#2) first', threadId: 4, what: "failed", tone: "bad" },
    ]);
  });

  it("reads a target-list change", () => {
    const digest = parseWatchDigest(
      [
        "[Archductor watch] Your targets changed. You now monitor:",
        "- workspace berlin (all chats)",
        '- chat "Count parity" (#12) in workspace changes-count',
        "Take a quick look at their current state and tell me briefly where each stands.",
      ].join("\n"),
    );
    expect(digest).toEqual({
      kind: "targets",
      targets: ["workspace berlin (all chats)", 'chat "Count parity" (#12) in workspace changes-count'],
    });
  });

  it("reads 'no longer monitoring'", () => {
    expect(parseWatchDigest("[Archductor watch] You are no longer monitoring anything.")).toEqual({ kind: "none" });
  });

  it("falls back to text for a watch message in an unknown shape", () => {
    expect(parseWatchDigest("[Archductor watch] Something new happened.")).toEqual({
      kind: "text",
      text: "Something new happened.",
    });
  });
});

describe("watchTone / changeCount", () => {
  it("colours what happened", () => {
    expect(watchTone("is waiting for input")).toBe("warn");
    expect(watchTone("failed")).toBe("bad");
    expect(watchTone("finished its turn")).toBe("done");
    expect(watchTone("idle")).toBe("muted");
  });

  it("pluralises", () => {
    expect(changeCount(1)).toBe("1 change");
    expect(changeCount(2)).toBe("2 changes");
  });
});
