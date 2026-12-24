import { describe, expect, it } from "vitest";
import {
  RowHeights,
  ThreadHeightCache,
  estimateRowHeight,
  rowAt,
  rowOffsets,
  rowsBetween,
} from "./virtualRows";

const row = (id: string, render_class = "assistant_chat", body = "hello") => ({ id, render_class, body });

describe("estimateRowHeight", () => {
  it("grows with wrapped lines and keeps tool cards to one line", () => {
    const short = estimateRowHeight(row("a", "assistant_chat", "one line"));
    const long = estimateRowHeight(row("b", "assistant_chat", "x".repeat(1000)));
    expect(long).toBeGreaterThan(short * 5);
    expect(estimateRowHeight(row("c", "command_card", "x".repeat(5000)))).toBe(30);
  });
});

describe("RowHeights", () => {
  it("prefers measurements and rescales estimates for the same class", () => {
    const h = new RowHeights();
    const a = row("a", "user_chat", "hi");
    const b = row("b", "user_chat", "hi");
    const estimate = h.get(b);
    expect(h.set(a, estimate * 2)).toBe(true);
    expect(h.get(a)).toBe(estimate * 2);
    // b was never seen, but user rows turned out twice the estimate.
    expect(h.get(b)).toBeCloseTo(estimate * 2);
    expect(h.set(a, estimate * 2 + 0.2)).toBe(false);
  });
});

describe("offsets and ranges", () => {
  const h = new RowHeights();
  const rows = Array.from({ length: 10 }, (_, i) => row(`r${i}`, "command_card"));
  const offsets = rowOffsets(rows, h, 2); // 32px per row

  it("accumulates height plus gap", () => {
    expect(offsets[0]).toBe(0);
    expect(offsets[1]).toBe(32);
    expect(offsets[10]).toBe(320);
  });

  it("finds the row under a y and clamps", () => {
    expect(rowAt(offsets, -50)).toBe(0);
    expect(rowAt(offsets, 33)).toBe(1);
    expect(rowAt(offsets, 10_000)).toBe(9);
  });

  it("returns the rows overlapping a band", () => {
    expect(rowsBetween(offsets, 40, 100)).toEqual({ start: 1, end: 4 });
    expect(rowsBetween(offsets, 280, 2000)).toEqual({ start: 8, end: 10 });
    expect(rowsBetween(rowOffsets([], h, 2), 0, 100)).toEqual({ start: 0, end: 0 });
  });
});

describe("ThreadHeightCache", () => {
  it("keeps the most recently used threads", () => {
    const cache = new ThreadHeightCache(2);
    const one = cache.for(1);
    one.set(row("x"), 99);
    cache.for(2);
    expect(cache.for(1)).toBe(one);
    cache.for(3); // evicts 2, the least recent
    expect(cache.for(1).get(row("x"))).toBe(99);
    expect(cache.for(2).size).toBe(0);
  });
});
