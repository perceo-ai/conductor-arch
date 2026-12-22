// The daemon posts "[Archductor watch]" messages into an Archductor's chat when
// what it watches changes (crates/core/src/archductors.rs `digest_message` and
// `targets_changed_message`). They arrive as ordinary user messages; this
// parses them so the timeline can show a compact card instead of the raw text.
// Anything it does not recognise falls back to plain text.

export const WATCH_PREFIX = "[Archductor watch]";

export type WatchTone = "warn" | "bad" | "done" | "muted";

export interface WatchChange {
  workspace: string;
  /** The chat's title, when the daemon knew one. */
  title?: string;
  threadId: number;
  /** What happened, as the daemon phrased it: "is waiting for input". */
  what: string;
  tone: WatchTone;
}

export type WatchDigest =
  /** Monitored chats changed state. */
  | { kind: "changes"; changes: WatchChange[] }
  /** The target list changed; `targets` is the new list as the daemon labelled it. */
  | { kind: "targets"; targets: string[] }
  /** The target list is now empty. */
  | { kind: "none" }
  /** A watch message in a shape this build does not know: shown as its text. */
  | { kind: "text"; text: string };

// "- berlin · chat "Fix the parser" (#12) is waiting for input"
// The title is optional, and greedy so a title holding a quote still parses:
// the anchor is the last `" (#<id>) ` in the line.
const CHANGE_LINE = /^- (.+?) · chat(?: "(.*)")? \(#(\d+)\) (.+)$/;

export function watchTone(what: string): WatchTone {
  const text = what.trim().toLowerCase();
  if (text.startsWith("is waiting for input")) return "warn";
  if (text.startsWith("looks stalled") || text.startsWith("failed")) return "bad";
  if (text.startsWith("finished")) return "done";
  return "muted";
}

export function isWatchMessage(body: string): boolean {
  return body.trimStart().startsWith(WATCH_PREFIX);
}

/** Parse a watch message, or null when `body` is not one. */
export function parseWatchDigest(body: string): WatchDigest | null {
  const text = body.trim();
  if (!text.startsWith(WATCH_PREFIX)) return null;
  const lines = text.split(/\r?\n/);
  const head = lines[0].slice(WATCH_PREFIX.length).trim();
  const bullets = lines.slice(1).filter((line) => line.startsWith("- "));

  if (/no longer monitoring/i.test(head)) return { kind: "none" };

  if (/targets changed/i.test(head)) {
    if (bullets.length === 0) return { kind: "text", text: head || text };
    return { kind: "targets", targets: bullets.map((line) => line.slice(2).trim()) };
  }

  const changes: WatchChange[] = [];
  for (const line of bullets) {
    const match = CHANGE_LINE.exec(line.trim());
    if (!match) continue;
    const [, workspace, title, id, what] = match;
    changes.push({
      workspace,
      title: title || undefined,
      threadId: Number(id),
      what,
      tone: watchTone(what),
    });
  }
  if (changes.length > 0) return { kind: "changes", changes };
  return { kind: "text", text: head || text };
}

/** "1 change" / "3 changes". */
export function changeCount(count: number): string {
  return `${count} ${count === 1 ? "change" : "changes"}`;
}
