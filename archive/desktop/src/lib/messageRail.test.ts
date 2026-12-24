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
  const marks = (count: number) =>
    Array.from({ length: count }, (_, i) => ({ id: `m${i}`, position: i * 7, preview: "" }));

  it("stacks ticks at a fixed pitch rather than spreading them over the column", () => {
    // Four messages in a 200px rail: a compact block, not one tick every 50px.
    const ticks = railTicks(marks(4), 400, 200, 6);
    expect(ticks.map((t) => t.y)).toEqual([91, 97, 103, 109]);
  });

  it("centres the stack in the rail", () => {
    const ticks = railTicks(marks(3), 400, 100, 6);
    const span = ticks.at(-1)!.y - ticks[0].y;
    expect(ticks[0].y).toBeCloseTo((100 - span) / 2, 5);
  });

  it("keeps the pitch whatever the messages' spacing in the thread", () => {
    // One message at the very start and one at the very end still sit 6px
    // apart: the rail indexes the messages, it does not map the scrollback.
    const ticks = railTicks(
      [
        { id: "a", position: 0, preview: "" },
        { id: "b", position: 11_000, preview: "" },
      ],
      11_001,
      300,
      6,
    );
    expect(ticks[1].y - ticks[0].y).toBe(6);
  });

  it("merges neighbours when there are more messages than the rail can hold", () => {
    const ticks = railTicks(marks(40), 400, 60, 6);
    expect(ticks).toHaveLength(10);
    expect(ticks.map((t) => t.count).reduce((a, b) => a + b)).toBe(40);
    expect(ticks[0]).toMatchObject({ index: 0, count: 4 });
  });

  it("caps a huge chat at one tick per pitch", () => {
    const ticks = railTicks(marks(5000), 30_000, 600, 6);
    expect(ticks.length).toBe(100);
    expect(ticks.at(-1)!.y).toBeLessThanOrEqual(600);
  });

  it("finds the tick holding the active message, merged or not", () => {
    const m = marks(40);
    const ticks = railTicks(m, 400, 60, 6);
    expect(activeTickIndex(ticks, m, "m1")).toBe(0);
    expect(activeTickIndex(ticks, m, "m39")).toBe(9);
    expect(activeTickIndex(ticks, m, null)).toBe(-1);
    expect(activeTickIndex(ticks, m, "missing")).toBe(-1);
  });
});
