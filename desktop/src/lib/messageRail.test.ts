import { describe, expect, it } from "vitest";
import { activeTickIndex, previewText, railTicks, userMarks, RAIL_PREVIEW_CHARS } from "./messageRail";

const item = (id: string, render_class: string, body = "") => ({
  id,
  sequence: 0,
  render_class,
  role_label: "",
  title: "",
  body,
  status: "complete",
  stream_state: "complete",
});

describe("userMarks", () => {
  it("indexes user messages by their position in the whole projection", () => {
    const marks = userMarks([
      item("u1", "user_chat", "first\n\nquestion"),
      item("a1", "assistant_chat"),
      item("c1", "command_card"),
      item("u2", "user_chat", "second"),
    ]);
    expect(marks).toEqual([
      { id: "u1", position: 0, preview: "first question" },
      { id: "u2", position: 3, preview: "second" },
    ]);
  });

  it("trims long previews", () => {
    expect(previewText("x".repeat(1000))).toHaveLength(RAIL_PREVIEW_CHARS);
  });
});

describe("railTicks", () => {
  const marks = (positions: number[]) => positions.map((p) => ({ id: `m${p}`, position: p, preview: "" }));

  it("places ticks by position in the conversation", () => {
    const ticks = railTicks(marks([0, 50, 100]), 101, 200);
    expect(ticks.map((t) => t.y)).toEqual([0, 100, 200]);
  });

  it("merges ticks closer than the minimum gap into the first", () => {
    const ticks = railTicks(marks([0, 1, 2, 100]), 101, 100, 4);
    expect(ticks).toHaveLength(2);
    expect(ticks[0]).toMatchObject({ index: 0, count: 3 });
    expect(ticks[1]).toMatchObject({ index: 3, count: 1 });
  });

  it("caps a huge chat at one tick per few pixels", () => {
    const many = marks(Array.from({ length: 5000 }, (_, i) => i * 6));
    expect(railTicks(many, 30_000, 600, 4).length).toBeLessThanOrEqual(151);
  });

  it("finds the tick holding the active message, merged or not", () => {
    const m = marks([0, 1, 2, 100]);
    const ticks = railTicks(m, 101, 100, 4);
    expect(activeTickIndex(ticks, m, "m1")).toBe(0);
    expect(activeTickIndex(ticks, m, "m100")).toBe(1);
    expect(activeTickIndex(ticks, m, null)).toBe(-1);
    expect(activeTickIndex(ticks, m, "missing")).toBe(-1);
  });
});
