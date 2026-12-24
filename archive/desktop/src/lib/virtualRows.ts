/**
 * Bookkeeping for the virtualized chat timeline.
 *
 * Only rows near the viewport are in the DOM; everything above and below is a
 * spacer whose height is the sum of the rows it stands for. A row's height is
 * known once it has been on screen (measured, margins included); until then it
 * is estimated from its text, scaled by how far off the estimates for that kind
 * of row have turned out to be.
 *
 * Heights are keyed by row id rather than position, so rows arriving at the end
 * of the thread, or one disappearing (a plan lifted into its card), do not
 * invalidate every measurement after it.
 */

export interface VirtualRow {
  id: string;
  render_class: string;
  body: string;
}

/** Rough wrapped line count of `text` at `width` characters per line. */
function wrappedLines(text: string, width: number): number {
  let lines = 0;
  let start = 0;
  for (;;) {
    const end = text.indexOf("\n", start);
    const len = (end < 0 ? text.length : end) - start;
    lines += Math.max(1, Math.ceil(len / width));
    if (end < 0) return lines;
    start = end + 1;
  }
}

/**
 * A first guess at a row's height in pixels, before it has ever rendered.
 * Only has to be in the right range: measured rows correct the per-class scale.
 */
export function estimateRowHeight(row: VirtualRow): number {
  switch (row.render_class) {
    case "user_chat":
      return 40 + 20 * wrappedLines(row.body, 80);
    case "assistant_chat":
      return 24 + 20 * wrappedLines(row.body, 100);
    case "reasoning_card":
      return 12 + 19 * wrappedLines(row.body, 110);
    default:
      // Tool and command cards render collapsed: one header line.
      return 30;
  }
}

export class RowHeights {
  private measured = new Map<string, number>();
  /** Per render class: measured and estimated totals over the measured rows. */
  private scale = new Map<string, { measured: number; estimated: number }>();

  /** Height of `row`: measured if it has been on screen, else estimated. */
  get(row: VirtualRow): number {
    const known = this.measured.get(row.id);
    if (known != null) return known;
    const estimate = estimateRowHeight(row);
    const s = this.scale.get(row.render_class);
    return s && s.estimated > 0 ? estimate * (s.measured / s.estimated) : estimate;
  }

  has(id: string): boolean {
    return this.measured.has(id);
  }

  /** Record a measured height. Returns whether anything changed. */
  set(row: VirtualRow, height: number): boolean {
    const previous = this.measured.get(row.id);
    if (previous != null && Math.abs(previous - height) < 0.5) return false;
    this.measured.set(row.id, height);
    if (previous == null) {
      const s = this.scale.get(row.render_class) ?? { measured: 0, estimated: 0 };
      s.measured += height;
      s.estimated += estimateRowHeight(row);
      this.scale.set(row.render_class, s);
    }
    return true;
  }

  get size(): number {
    return this.measured.size;
  }
}

/**
 * `offsets[i]` is where row `i` starts, relative to row 0; `offsets[n]` is the
 * total. Every row is followed by `gap` (the flex gap of the message column).
 */
export function rowOffsets(
  rows: readonly VirtualRow[],
  heights: RowHeights,
  gap: number,
): Float64Array {
  const offsets = new Float64Array(rows.length + 1);
  for (let i = 0; i < rows.length; i++) offsets[i + 1] = offsets[i] + heights.get(rows[i]) + gap;
  return offsets;
}

/** Index of the row containing `y` (clamped to the list). */
export function rowAt(offsets: Float64Array, y: number): number {
  const n = offsets.length - 1;
  if (n <= 0) return 0;
  let lo = 0;
  let hi = n - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (offsets[mid] <= y) lo = mid;
    else hi = mid - 1;
  }
  return lo;
}

export interface RowRange {
  start: number;
  end: number;
}

/** The rows overlapping `[top, bottom]`, in row coordinates. */
export function rowsBetween(offsets: Float64Array, top: number, bottom: number): RowRange {
  const n = offsets.length - 1;
  if (n <= 0) return { start: 0, end: 0 };
  const start = rowAt(offsets, top);
  const end = Math.min(n, Math.max(start + 1, rowAt(offsets, bottom) + 1));
  return { start, end };
}

/**
 * Bounded LRU of per-thread row heights, so going back to a chat lands where it
 * was left without re-measuring — and so a long session does not keep the
 * heights of every chat it ever opened.
 */
export class ThreadHeightCache {
  private map = new Map<number, RowHeights>();
  constructor(private readonly capacity: number) {}

  for(threadId: number): RowHeights {
    let heights = this.map.get(threadId);
    if (heights) {
      this.map.delete(threadId);
    } else {
      heights = new RowHeights();
    }
    this.map.set(threadId, heights);
    while (this.map.size > this.capacity) {
      const oldest = this.map.keys().next().value as number;
      this.map.delete(oldest);
    }
    return heights;
  }
}
