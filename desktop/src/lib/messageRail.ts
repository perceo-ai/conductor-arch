import type { ArchcarProjectionItem } from "@/bridge/protocol";
import { stripArchductorMetadata } from "./chatFormat";

/**
 * The message navigation rail: one tick per user message, placed by where the
 * message sits in the conversation.
 *
 * It is driven from projection metadata, never from rendered rows — the
 * timeline is virtualized, so most messages have no DOM, and the oldest may not
 * even be held in memory (see `CHAT_RETAINED_ITEMS`). A mark is therefore built
 * from the thread's *whole* projection when it arrives, and carries only what
 * the rail needs: the row id to jump to, the item's position, and a short
 * preview.
 */
export interface UserMark {
  id: string;
  /** Index of the item in the thread's full projection. */
  position: number;
  /** First line(s) of the message, trimmed for the hover preview. */
  preview: string;
}

export const RAIL_PREVIEW_CHARS = 140;

/** The rail is noise on a short chat: below this many user messages it hides. */
export const RAIL_MIN_USER_MESSAGES = 4;

/**
 * Minimum pixels between two ticks before they share one.
 *
 * A tick is a 2px line, so this is the line plus ~4px of air: close enough to
 * read as a comb down the gutter, far enough apart that the ticks stay
 * countable instead of merging into a second scrollbar.
 */
export const RAIL_MIN_TICK_GAP_PX = 6;

export function previewText(body: string): string {
  const text = stripArchductorMetadata(body).replace(/\s+/g, " ").trim();
  return text.length > RAIL_PREVIEW_CHARS ? `${text.slice(0, RAIL_PREVIEW_CHARS - 1)}…` : text;
}

/** Every user message in a projection, in order. */
export function userMarks(items: readonly ArchcarProjectionItem[]): UserMark[] {
  const marks: UserMark[] = [];
  for (let i = 0; i < items.length; i++) {
    const item = items[i];
    if (item.render_class !== "user_chat") continue;
    marks.push({ id: item.id, position: i, preview: previewText(item.body) });
  }
  return marks;
}

export interface RailTick {
  /** The mark this tick jumps to: the first message in its bucket. */
  mark: UserMark;
  /** Index of that mark in the marks list. */
  index: number;
  /** How many messages share this tick (more than one on a crowded rail). */
  count: number;
  /** Offset from the top of the rail, in pixels. */
  y: number;
}

/**
 * Lay marks out on a rail `height` pixels tall. A mark's y is its position as a
 * fraction of the conversation. Marks closer together than `minGap` share the
 * first one's tick, so a thousand-message chat draws a few hundred ticks at
 * most, not a thousand overlapping ones.
 */
export function railTicks(
  marks: readonly UserMark[],
  total: number,
  height: number,
  minGap = RAIL_MIN_TICK_GAP_PX,
): RailTick[] {
  if (marks.length === 0 || height <= 0) return [];
  const span = Math.max(1, total - 1);
  const ticks: RailTick[] = [];
  for (let i = 0; i < marks.length; i++) {
    const y = Math.min(height, Math.max(0, (marks[i].position / span) * height));
    const last = ticks.at(-1);
    if (last && y - last.y < minGap) {
      last.count += 1;
      continue;
    }
    ticks.push({ mark: marks[i], index: i, count: 1, y });
  }
  return ticks;
}

/**
 * The tick for the part of the chat in view: the one holding the last user
 * message at or above `activeMarkId`'s position. `activeMarkId` is the user
 * message the reader is in (the nearest one above the top visible row).
 */
export function activeTickIndex(ticks: readonly RailTick[], marks: readonly UserMark[], activeMarkId: string | null): number {
  if (activeMarkId == null || ticks.length === 0) return -1;
  const markIndex = marks.findIndex((m) => m.id === activeMarkId);
  if (markIndex < 0) return -1;
  let lo = 0;
  let hi = ticks.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (ticks[mid].index <= markIndex) lo = mid;
    else hi = mid - 1;
  }
  return ticks[lo].index <= markIndex ? lo : -1;
}
