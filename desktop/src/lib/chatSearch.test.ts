import { describe, expect, it } from "vitest";
import {
  matchCountLabel,
  matchNearestPosition,
  searchChatItems,
  searchableText,
  stepMatch,
} from "./chatSearch";

const item = (
  id: string,
  body: string,
  extra: { title?: string; parent_id?: string | null } = {},
) => ({
  id,
  sequence: 0,
  render_class: "assistant_chat",
  role_label: "",
  title: extra.title ?? "",
  body,
  status: "complete",
  stream_state: "complete",
  parent_id: extra.parent_id ?? null,
});

describe("searchChatItems", () => {
  it("finds items anywhere in the projection, not just recent ones", () => {
    const items = [
      item("a", "the needle is here, right at the start"),
      ...Array.from({ length: 500 }, (_, i) => item(`f${i}`, "filler")),
      item("z", "and the NEEDLE again at the end"),
    ];
    expect(searchChatItems(items, "needle").map((m) => m.id)).toEqual(["a", "z"]);
  });

  it("matches case-insensitively and reports one match per item", () => {
    const matches = searchChatItems([item("a", "Needle needle NEEDLE")], "needle");
    expect(matches).toHaveLength(1);
  });

  it("searches a card's title as well as its body", () => {
    const matches = searchChatItems([item("a", "nothing", { title: "cargo test --needle" })], "needle");
    expect(matches.map((m) => m.id)).toEqual(["a"]);
  });

  it("anchors a subagent's row to the card that renders it", () => {
    const matches = searchChatItems(
      [
        item("u", "a question"),
        item("agent", "Agent card"),
        item("child", "the needle lives in a subagent", { parent_id: "agent" }),
      ],
      "needle",
    );
    expect(matches).toEqual([
      expect.objectContaining({ id: "child", anchorId: "agent", position: 1 }),
    ]);
  });

  it("orders matches by where their row sits in the thread", () => {
    const matches = searchChatItems(
      [item("a", "needle"), item("b", "nothing"), item("c", "needle")],
      "needle",
    );
    expect(matches.map((m) => m.position)).toEqual([0, 2]);
  });

  it("keeps a snippet around the hit rather than the whole message", () => {
    const [match] = searchChatItems([item("a", `${"x".repeat(400)} needle ${"y".repeat(400)}`)], "needle");
    expect(match.snippet).toContain("needle");
    expect(match.snippet.length).toBeLessThan(150);
    expect(match.snippet.startsWith("…")).toBe(true);
    expect(match.snippet.endsWith("…")).toBe(true);
  });

  it("finds nothing for an empty or blank query", () => {
    expect(searchChatItems([item("a", "needle")], "")).toEqual([]);
    expect(searchChatItems([item("a", "needle")], "   ")).toEqual([]);
  });

  it("ignores the metadata the renderer never shows", () => {
    expect(searchableText(item("a", "<archductor_metadata>needle</archductor_metadata> visible"))).toBe(
      "visible",
    );
  });
});

describe("stepMatch", () => {
  it("wraps in both directions", () => {
    expect(stepMatch(0, 3, 1)).toBe(1);
    expect(stepMatch(2, 3, 1)).toBe(0);
    expect(stepMatch(0, 3, -1)).toBe(2);
  });

  it("starts at the first match going forwards and the last going back", () => {
    expect(stepMatch(-1, 3, 1)).toBe(0);
    expect(stepMatch(-1, 3, -1)).toBe(2);
  });

  it("has nothing to step to without matches", () => {
    expect(stepMatch(-1, 0, 1)).toBe(-1);
  });
});

describe("matchNearestPosition", () => {
  const matches = [
    { id: "a", anchorId: "a", position: 2, snippet: "" },
    { id: "b", anchorId: "b", position: 9, snippet: "" },
  ];

  it("picks the first match at or after the row on screen", () => {
    expect(matchNearestPosition(matches, 0)).toBe(0);
    expect(matchNearestPosition(matches, 3)).toBe(1);
  });

  it("falls back to the last match when the reader is past them all", () => {
    expect(matchNearestPosition(matches, 100)).toBe(1);
    expect(matchNearestPosition([], 0)).toBe(-1);
  });
});

describe("matchCountLabel", () => {
  it("counts from one, and says when more history is still being searched", () => {
    expect(matchCountLabel(0, 3, false)).toBe("1 of 3");
    expect(matchCountLabel(0, 3, true)).toBe("1 of 3, searching…");
    expect(matchCountLabel(-1, 0, false)).toBe("No results");
    expect(matchCountLabel(-1, 0, true)).toBe("Searching…");
  });
});
