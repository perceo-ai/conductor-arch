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
 * Distance between two ticks, centre to centre.
 *
 * A tick is a 2px line, so this is the line plus ~4px of air: close enough to
 * read as one comb, far enough apart that the ticks stay countable instead of
 * merging into a second scrollbar.
 */
export const RAIL_TICK_PITCH_PX = 6;

/** Older name for the pitch, kept so callers outside this file still build. */
export const RAIL_MIN_TICK_GAP_PX = RAIL_TICK_PITCH_PX;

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
 * Lay marks out as one compact stack of evenly pitched ticks, centred in a
 * rail `height` pixels tall.
 *
 * Spacing ticks by where their message falls in the conversation spread a
 * dozen messages over the whole column, which read as scattered scratches
 * rather than as a list. The rail is an index of the messages, not a map of
 * the scrollback — the scrollbar beside it already shows position — so the
 * ticks sit at a fixed pitch and stay a single block the eye can take in.
 *
 * A chat with more messages than the rail has room for merges neighbours into
 * one tick (which then says how many it stands for), so the stack always
 * fits.
 */
export function railTicks(
  marks: readonly UserMark[],
  _total: number,
  height: number,
  pitch = RAIL_TICK_PITCH_PX,
): RailTick[] {
  if (marks.length === 0 || height <= 0 || pitch <= 0) return [];
  // How many ticks fit, and therefore how many marks each one stands for.
  const fits = Math.max(1, Math.floor(height / pitch));
  const drawn = Math.min(marks.length, fits);
  const per = marks.length / drawn;
  const top = Math.max(0, (height - (drawn - 1) * pitch) / 2);

  const ticks: RailTick[] = [];
  for (let i = 0; i < drawn; i++) {
    const from = Math.round(i * per);
    const to = i === drawn - 1 ? marks.length : Math.round((i + 1) * per);
    ticks.push({
      mark: marks[from],
      index: from,
      count: Math.max(1, to - from),
      y: top + i * pitch,
    });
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
