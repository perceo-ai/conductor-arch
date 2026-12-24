import type { ArchcarProjectionItem } from "@/bridge/protocol";
import { stripArchductorMetadata } from "./chatFormat";

/**
 * Find-in-chat over the thread's projection rather than its DOM.
 *
 * The message column is virtualized, so only a viewport of rows exists as
 * elements and the browser's own find would see a few dozen messages out of
 * thousands. Searching the projection instead means every fetched row is
 * searched whether or not it is mounted, and a match carries the id of the
 * top-level row to scroll to — the timeline can jump to a row that is not
 * mounted, and will wait for one that is not fetched yet.
 */
export interface ChatMatch {
  /** Id of the item the text was found in — a subagent row keeps its own id. */
  id: string;
  /**
   * Id of the top-level row to scroll to. The same as `id` for a top-level
   * row; a subagent's row resolves to the Agent card that holds it, which is
   * the thing the timeline can place.
   */
  anchorId: string;
  /** Index of the anchor row in the top-level list, for ordering. */
  position: number;
  /** A little of the matched text, centred on the hit. */
  snippet: string;
}

/** Characters of context kept either side of a hit in the snippet. */
export const SNIPPET_CONTEXT = 48;

// Stripping metadata and collapsing whitespace over thousands of rows is the
// expensive half of a search, and a chat is searched again on every projection
// refresh — four times a second through a streaming turn. Rows barely ever
// change once complete, so the text is kept until the row's own text does.
const textCache = new Map<string, { source: string; text: string }>();
const TEXT_CACHE_MAX = 30000;

/** Searchable text of one item: its title (e.g. a command) and its body. */
export function searchableText(item: ArchcarProjectionItem): string {
  const source = `${item.title ?? ""}\u0000${item.body ?? ""}`;
  const cached = textCache.get(item.id);
  if (cached && cached.source === source) return cached.text;
  const text = `${item.title ?? ""} ${stripArchductorMetadata(item.body ?? "")}`
    .replace(/\s+/g, " ")
    .trim();
  if (textCache.size >= TEXT_CACHE_MAX) textCache.clear();
  textCache.set(item.id, { source, text });
  return text;
}

/** Test seam: forget the cached row text. */
export function resetSearchableTextCache(): void {
  textCache.clear();
}

function snippetAround(text: string, at: number, length: number): string {
  const from = Math.max(0, at - SNIPPET_CONTEXT);
  const to = Math.min(text.length, at + length + SNIPPET_CONTEXT);
  return `${from > 0 ? "…" : ""}${text.slice(from, to)}${to < text.length ? "…" : ""}`;
}

/**
 * Every item whose text contains `query`, in thread order.
 *
 * One match per item, not per occurrence: the unit a reader navigates is the
 * message, and a long reply that says a word nine times should not cost nine
 * presses of "next".
 */
export function searchChatItems(
  items: readonly ArchcarProjectionItem[],
  query: string,
): ChatMatch[] {
  const needle = query.trim().toLowerCase();
  if (needle.length === 0) return [];

  // Top-level rows are what the timeline can scroll to; a nested row resolves
  // to the ancestor that renders it.
  const byId = new Map<string, ArchcarProjectionItem>();
  for (const item of items) byId.set(item.id, item);
  const positionOf = new Map<string, number>();
  let position = 0;
  for (const item of items) {
    if (item.parent_id == null) positionOf.set(item.id, position++);
  }
  const anchorOf = (item: ArchcarProjectionItem): string | null => {
    let current: ArchcarProjectionItem | undefined = item;
    // Cycles cannot happen in a projection, but a bounded walk is cheap
    // insurance against one from a daemon that disagrees.
    for (let hops = 0; current && hops < 32; hops++) {
      if (current.parent_id == null) return current.id;
      current = byId.get(current.parent_id);
    }
    return null;
  };

  const matches: ChatMatch[] = [];
  for (const item of items) {
    const text = searchableText(item);
    const at = text.toLowerCase().indexOf(needle);
    if (at < 0) continue;
    const anchorId = anchorOf(item);
    if (anchorId == null) continue;
    matches.push({
      id: item.id,
      anchorId,
      position: positionOf.get(anchorId) ?? 0,
      snippet: snippetAround(text, at, needle.length),
    });
  }
  matches.sort((a, b) => a.position - b.position);
  return matches;
}

/** Wrap `current` by `delta` within `total` matches. -1 when there are none. */
export function stepMatch(current: number, total: number, delta: number): number {
  if (total <= 0) return -1;
  if (current < 0) return delta >= 0 ? 0 : total - 1;
  return (((current + delta) % total) + total) % total;
}

/**
 * The match nearest a row the reader is already looking at, so opening find
 * continues from where they are rather than from the top of the thread.
 */
export function matchNearestPosition(matches: readonly ChatMatch[], position: number): number {
  if (matches.length === 0) return -1;
  for (let i = 0; i < matches.length; i++) {
    if (matches[i].position >= position) return i;
  }
  return matches.length - 1;
}

export function matchCountLabel(current: number, total: number, searching: boolean): string {
  if (total === 0) return searching ? "Searching…" : "No results";
  const of = `${current + 1} of ${total}`;
  return searching ? `${of}, searching…` : of;
}
