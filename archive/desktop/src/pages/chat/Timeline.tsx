import {
  For,
  Show,
  createEffect,
  createMemo,
  createResource,
  createSignal,
  on,
  onCleanup,
  onMount,
} from "solid-js";
import type { JSX } from "solid-js";
import {
  chatStore,
  expandThreadProjection,
  interactionsStore,
} from "@/store";
import { timelineItemsForSlice } from "@/store/chat";
import type {
  ArchcarProjectionItem,
} from "@/bridge/protocol";
import {
  forkableTurnEndIds,
  isDisplayableTimelineItem,
  nestTimelineItems,
  showsNewChatIntro,
  timelineScrollSignature,
  withoutPlanSource,
} from "@/lib/timeline";
import { isNearScrollBottom, scrollBottomTop } from "@/lib/chatScroll";
import {
  ThreadHeightCache,
  rowAt,
  rowOffsets,
  rowsBetween,
  type RowRange,
} from "@/lib/virtualRows";
import { userMarks } from "@/lib/messageRail";
import {
  matchNearestPosition,
  searchChatItems,
  stepMatch,
  type ChatMatch,
} from "@/lib/chatSearch";
import { chatFindStore } from "@/store/chatFind";
import DotGridLoader from "@/components/DotGridLoader";
import {
  chatGenerationState,
  generationLabel,
  showsGenerationLoader,
  type ChatGenerationState
} from "@/lib/chatGeneration";
import { NewChatIntro } from "./NewChatIntro";
import { TimelineItem, isInlineRowClass } from "./TimelineItem";
import { MessageRail } from "./MessageRail";
import { FindInChat } from "./FindInChat";
import { loadWorkspaceFiles } from "@/lib/workspaceFiles";
import { PlanCard } from "./Interactions";

/** Rows mounted beyond each edge of the viewport, in pixels. */
const OVERSCAN_PX = 1200;

/**
 * How far below the top of the viewport a find match lands. The find bar
 * floats over the top of the column, so a match placed flush with the top
 * would sit behind it.
 */
const FIND_MATCH_TOP_GAP_PX = 64;

/** Where a chat was left: pinned to the newest row, or a row and an offset into it. */
type ScrollAnchor = { kind: "bottom" } | { kind: "row"; id: string; offset: number };

// Per-thread state that outlives the component: switching workspaces unmounts
// the chat surface, and coming back should land where the reader left off
// without re-measuring every row. Both are bounded.
const heightCache = new ThreadHeightCache(8);
const savedAnchors = new Map<number, ScrollAnchor>();
const SAVED_ANCHORS_MAX = 64;

function saveAnchor(threadId: number, anchor: ScrollAnchor) {
  savedAnchors.delete(threadId);
  savedAnchors.set(threadId, anchor);
  while (savedAnchors.size > SAVED_ANCHORS_MAX) {
    savedAnchors.delete(savedAnchors.keys().next().value as number);
  }
}

// The scrolling message column, including follow-the-bottom behaviour and the
// generation loader that trails the last message.
//
// The column is virtualized: only rows within `OVERSCAN_PX` of the viewport are
// mounted, and spacers stand in for the rest at their measured height
// (estimated per render class until a row has been on screen). Every fetched
// row is therefore reachable by scrolling, and the DOM — with the markdown and
// highlighting behind it — costs a viewport rather than a thread. How much is
// fetched is the projection window in `store/reducer.ts`.
export function Timeline(props: {
  threadId: number;
  workspace: string;
  /**
   * What an empty chat shows instead of the workspace new-chat screen. The
   * Archductor page uses it: its chat lives in a hidden workspace with no
   * branch, transcripts or plans worth offering.
   */
  intro?: () => JSX.Element;
}) {
  let scrollRef: HTMLDivElement | undefined;
  let messagesRef: HTMLDivElement | undefined;
  // Only used to work out where a sent message's file chip points; a chip whose
  // name isn't in the list simply stays inert, so the list arriving late costs
  // nothing but a re-render.
  const [workspaceFiles] = createResource(() => props.workspace, loadWorkspaceFiles);
  let followBottom = true;
  // The thread on screen, kept apart from `props.threadId`: at cleanup the
  // parent may already have dropped the thread that prop reads from.
  let shownThread = props.threadId;
  const slice = () => chatStore.slice(props.threadId);
  const pendingPlan = () => {
    const pending = interactionsStore.pending(props.threadId);
    return pending?.kind === "plan_approval" ? pending : null;
  };
  // Subagent rows live inside the Agent card that spawned them, so everything
  // below — turn boundaries, the virtual window, the new-chat intro — counts
  // top-level rows only.
  const displayableItems = createMemo(() =>
    timelineItemsForSlice(slice()).filter(isDisplayableTimelineItem),
  );
  const nested = createMemo(() => nestTimelineItems(displayableItems()));
  const items = createMemo<ArchcarProjectionItem[]>(() =>
    // The plan card renders the plan, so the assistant message it was lifted
    // from must not render it a second time.
    withoutPlanSource(nested().top, pendingPlan()?.detail),
  );
  const generation = createMemo<ChatGenerationState>(() =>
    chatGenerationState({
      session: slice().session,
      phase: slice().phase,
      blockedOnUser: interactionsStore.pending(props.threadId) != null
    }),
  );
  const forkableItems = createMemo(() =>
    forkableTurnEndIds(items(), generation() === "idle", slice().projectionLeadingUserTurn),
  );
  // Readiness watchdog: a session that never reports ready (e.g. the agent CLI
  // hangs on a first-run prompt) shouldn't read as an endless "Starting". After
  // a grace period the loader says so plainly.
  const [slowStart, setSlowStart] = createSignal(false);
  createEffect(() => {
    if (generation() === "idle") {
      setSlowStart(false);
      return;
    }
    const timer = setTimeout(() => setSlowStart(true), 15000);
    onCleanup(() => clearTimeout(timer));
  });
  // An interrupted (or crashed) turn leaves its command/tool cards marked
  // "running". Once the agent is idle nothing is running, so those must stop
  // spinning — a permanent spinner reads as a hung app.
  const agentIdle = () => {
    const session = slice().session;
    return session == null || session.ready === true;
  };
  const sessionAlive = () => slice().session != null;

  // Rows the daemon holds that this renderer did not ask for. Counted in the
  // daemon's units — the fetched projection nested the same way, not the
  // display-filtered list — so rows dropped by filtering, and locally pending
  // rows that were never fetched, do not read as withheld history.
  //
  // Everything fetched is mounted virtually, so this is the only thing
  // "Show earlier messages" is about now: there is no mounted-row cap.
  const fetchedTopLevelCount = createMemo(() => nestTimelineItems(slice().projection).top.length);
  const withheldOlder = () => Math.max(0, (slice().projectionTotal ?? 0) - fetchedTopLevelCount());

  // ── Virtual window ─────────────────────────────────────────────────────────
  const heights = createMemo(() => heightCache.for(props.threadId));
  const [heightsVersion, setHeightsVersion] = createSignal(0);
  let gap = 0;
  const offsets = createMemo(() => {
    heightsVersion();
    return rowOffsets(items(), heights(), gap);
  });
  const [range, setRange] = createSignal<RowRange>({ start: 0, end: 0 }, {
    equals: (a, b) => a.start === b.start && a.end === b.end,
  });
  const clampedRange = createMemo(() => {
    const n = items().length;
    const r = range();
    const end = Math.min(r.end, n);
    return { start: Math.min(r.start, end), end };
  });
  const mountedRows = createMemo(() => {
    const r = clampedRange();
    return items().slice(r.start, r.end);
  });
  const topPad = () => {
    const r = clampedRange();
    return r.start > 0 ? Math.max(0, offsets()[r.start] - gap) : 0;
  };
  const bottomPad = () => {
    const r = clampedRange();
    const off = offsets();
    const n = off.length - 1;
    return r.end < n ? Math.max(0, off[n] - off[r.end] - gap) : 0;
  };
  // The spacer stands in for the row above the window, so the first mounted row
  // gets the spacing it would have had after that row (see the
  // `[data-virtual-prev]` rules beside the transcript rhythm rules).
  const spacerPrev = () => {
    const r = clampedRange();
    const prev = r.start > 0 ? items()[r.start - 1] : undefined;
    return prev && isInlineRowClass(prev.render_class) ? "inline" : undefined;
  };

  // Rows already present when the chat opened, or scrolled back into the
  // window, must not replay the "new message" entrance.
  let knownIds = new Set<string>();
  const rowOf = new WeakMap<Element, ArchcarProjectionItem>();

  /** Where row 0 begins, in scroll-content coordinates. */
  let origin = 0;
  function measureOrigin() {
    const el = scrollRef;
    const col = messagesRef;
    if (!el || !col) return origin;
    const first = col.querySelector<HTMLElement>("[data-virtual-top], [data-row-id]");
    if (!first) return origin;
    const top = first.getBoundingClientRect().top - el.getBoundingClientRect().top + el.scrollTop;
    if (first.hasAttribute("data-virtual-top")) {
      origin = top;
    } else {
      const index = clampedRange().start;
      origin = top - parseFloat(getComputedStyle(first).marginTop || "0") - offsets()[index];
    }
    return origin;
  }

  function bottomRange(): RowRange {
    const off = offsets();
    const total = off[off.length - 1];
    const vh = scrollRef?.clientHeight ?? 0;
    return rowsBetween(off, total - vh - OVERSCAN_PX, total);
  }

  function rangeAround(index: number): RowRange {
    const off = offsets();
    const vh = scrollRef?.clientHeight ?? 0;
    return rowsBetween(off, off[index] - OVERSCAN_PX, off[index] + vh + OVERSCAN_PX);
  }

  function rangeFromScroll(): RowRange {
    const el = scrollRef;
    if (!el) return range();
    const top = el.scrollTop - measureOrigin();
    return rowsBetween(offsets(), top - OVERSCAN_PX, top + el.clientHeight + OVERSCAN_PX);
  }

  // `scroll-behavior: smooth` is set on the scroller, so a plain scrollTop
  // write animates. Repositioning after a switch, a jump or a measurement has
  // to be instant.
  function scrollToInstant(top: number) {
    scrollRef?.scrollTo({ top, behavior: "instant" as ScrollBehavior });
  }

  function pinBottom() {
    const el = scrollRef;
    if (el) scrollToInstant(scrollBottomTop(el));
  }

  /**
   * The row the viewport starts in, and how much content stands above it.
   *
   * This is what keeps the reader in place when the column's geometry changes
   * under them: older messages arriving above, or a row's estimated height
   * being replaced by its real one. Both move everything below by some number
   * of pixels, and that number is the difference between the `above` recorded
   * here and the same row's offset afterwards.
   *
   * `inner` covers what that misses: growth inside the row itself, above the
   * line the reader is on — an image loading in an earlier action of an
   * expanded Agent card. The row's start does not move, but what they were
   * reading does. Browser scroll anchoring is off on the scroller (it would
   * repeat the between-row correction), so this does its job for the one row
   * that needs it: what sits at the top edge of the viewport inside the row —
   * see `nodeAtLine` — and where it sat relative to the row's top.
   */
  type InnerAnchor = { node: Node; at: number };
  type ViewAnchor = { id: string; above: number; within: number; inner: InnerAnchor | null };
  let viewAnchor: ViewAnchor | null = null;
  const rowEls = new Map<string, HTMLElement>();

  /** Border box plus margins: what the row observer records for a row. */
  function outerHeight(el: Element, box = el.getBoundingClientRect().height) {
    const style = getComputedStyle(el);
    return box + parseFloat(style.marginTop || "0") + parseFloat(style.marginBottom || "0");
  }

  /** A node's box, or null for one with no box of its own laid out. */
  function boxOf(node: Node): DOMRect | null {
    let r: DOMRect | null = null;
    if (node instanceof Element) r = node.getBoundingClientRect();
    else if (node.nodeType === Node.TEXT_NODE && node.textContent?.trim()) {
      const range = document.createRange();
      range.selectNodeContents(node);
      // Not every DOM measures ranges (jsdom does not); the parent element
      // stands in for its text there.
      r = typeof range.getBoundingClientRect === "function" ? range.getBoundingClientRect() : null;
    }
    return r && (r.width > 0 || r.height > 0) ? r : null;
  }

  /**
   * What is at the line `y` (viewport coordinates) inside `parent`: the
   * deepest node crossing it — text included, since the line is most often
   * in the middle of a paragraph — or, where the line falls in a gap, the
   * first node starting below it.
   *
   * Never a later sibling of something that crosses the line: that sibling
   * moves when the crossing node grows below the reader (command output
   * appended to a card they are partway through), and would read as the
   * reader's line moving when it has not.
   */
  function nodeAtLine(parent: Element, y: number): Node | null {
    for (const node of Array.from(parent.childNodes)) {
      const r = boxOf(node);
      if (!r || r.bottom <= y) continue; // no box, or wholly above the line
      if (r.top >= y) return node;
      return node instanceof Element ? (nodeAtLine(node, y) ?? node) : node;
    }
    return null;
  }

  function topOf(node: Node): number {
    return (boxOf(node) ?? node.parentElement?.getBoundingClientRect())?.top ?? 0;
  }

  function readInnerAnchor(rowEl: HTMLElement): InnerAnchor | null {
    const y = scrollRef?.getBoundingClientRect().top ?? 0;
    const node = nodeAtLine(rowEl, y);
    return node ? { node, at: topOf(node) - rowEl.getBoundingClientRect().top } : null;
  }

  /** How far the inner anchor has moved within its row since it was read. */
  function innerShift(anchor: ViewAnchor): number {
    const rowEl = rowEls.get(anchor.id);
    const inner = anchor.inner;
    if (!rowEl || !inner || !inner.node.isConnected || !rowEl.contains(inner.node)) return 0;
    return topOf(inner.node) - rowEl.getBoundingClientRect().top - inner.at;
  }

  function readViewAnchor(): ViewAnchor | null {
    const el = scrollRef;
    if (!el || items().length === 0) return null;
    const top = Math.max(0, el.scrollTop - measureOrigin());
    const off = offsets();
    const index = rowAt(off, top);
    const row = items()[index];
    if (!row) return null;
    const rowEl = rowEls.get(row.id);
    let inner = rowEl ? readInnerAnchor(rowEl) : null;
    // The row has changed size and the row observer has not caught up (a
    // frame can run before it). Re-reading now would take the growth as the
    // starting point and the correction would come out zero: keep the old
    // reading until the observer has applied it.
    const previous = viewAnchor;
    if (
      rowEl &&
      previous?.id === row.id &&
      previous.inner?.node.isConnected &&
      Math.abs(outerHeight(rowEl) - heights().get(row)) >= 0.5
    ) {
      inner = previous.inner;
    }
    return { id: row.id, above: off[index], within: top - off[index], inner };
  }

  /**
   * Take the shift out of the scroll position, as a difference.
   *
   * Deliberately never a destination: an absolute scroll worked out from
   * `offsets()` is only as good as the estimates in it, and when those were
   * short the write landed at the top of the thread — which is the bug this
   * replaces. A difference cannot do that: if nothing moved it is zero, and
   * if something did it is exactly how far.
   */
  function keepViewAnchored() {
    const el = scrollRef;
    const anchor = viewAnchor;
    if (!el || !anchor || followBottom || pendingAnchor) return;
    const index = items().findIndex((row) => row.id === anchor.id);
    // The row the reader was on is gone (a thread switch, a message
    // withdrawn): leave the scroll alone rather than guess.
    if (index < 0) return;
    const above = offsets()[index];
    const within = innerShift(anchor);
    const shift = above - anchor.above + within;
    if (shift !== 0) {
      // Instant: the scroller is smooth, so `scrollTop +=` would animate, and a
      // measurement landing mid-animation would replace the unfinished move
      // and lose part of the correction.
      scrollToInstant(el.scrollTop + shift);
      lastScrollTop = el.scrollTop;
    }
    const inner = anchor.inner && { node: anchor.inner.node, at: anchor.inner.at + within };
    viewAnchor = { id: anchor.id, above, within: anchor.within, inner };
  }

  /** The row at the top of the viewport and how far into it the view starts. */
  function captureAnchor(): ScrollAnchor {
    if (followBottom) return { kind: "bottom" };
    const el = scrollRef;
    if (!el || items().length === 0) return lastAnchor;
    const top = el.scrollTop - measureOrigin();
    const off = offsets();
    const index = rowAt(off, Math.max(0, top));
    const row = items()[index];
    if (!row) return lastAnchor;
    // Never negative: a viewport that starts above row 0 is simply at the top,
    // and a saved anchor carrying a negative offset re-opened the chat at
    // scroll zero every time.
    return { kind: "row", id: row.id, offset: Math.max(0, top - off[index]) };
  }

  let lastAnchor: ScrollAnchor = { kind: "bottom" };
  /** Set while a position is waiting to be applied (thread switch, jump, reveal). */
  let pendingAnchor: (ScrollAnchor & { waitForRow?: boolean }) | null = null;
  const [activeRowIndex, setActiveRowIndex] = createSignal(-1);

  /**
   * Apply `pendingAnchor` once the rows it needs are present. The window is set
   * synchronously, so those rows are in the DOM by the end of this update; the
   * scroll position is then set in a microtask, after that DOM exists.
   */
  function applyAnchor() {
    const a = pendingAnchor;
    if (!a || !scrollRef || items().length === 0) return;
    if (a.kind === "row") {
      const index = items().findIndex((row) => row.id === a.id);
      if (index < 0) {
        // A position waiting on rows still being fetched keeps waiting; a saved
        // position whose row is gone falls back to the newest message.
        if (a.waitForRow) return;
        pendingAnchor = { kind: "bottom" };
        applyAnchor();
        return;
      }
      pendingAnchor = null;
      followBottom = false;
      setRange(rangeAround(index));
      queueMicrotask(() => {
        const el = scrollRef;
        if (!el) return;
        const at = items().findIndex((row) => row.id === a.id);
        if (at < 0) return;
        scrollToInstant(measureOrigin() + offsets()[at] + a.offset);
        lastScrollTop = el.scrollTop;
        followBottom = isNearScrollBottom(el);
        lastAnchor = captureAnchor();
        viewAnchor = readViewAnchor();
        updateActiveRow();
      });
      return;
    }
    pendingAnchor = null;
    followBottom = true;
    setRange(bottomRange());
    lastAnchor = { kind: "bottom" };
    queueMicrotask(() => {
      pinBottom();
      viewAnchor = null;
      updateActiveRow();
    });
  }

  function markAllKnown() {
    knownIds = new Set(items().map((row) => row.id));
  }

  // A different chat starts where it was left — or at its newest message.
  createEffect(
    on(
      () => props.threadId,
      (threadId, previous) => {
        if (previous != null) saveAnchor(previous, lastAnchor);
        shownThread = threadId;
        pendingAnchor = savedAnchors.get(threadId) ?? { kind: "bottom" };
        followBottom = pendingAnchor.kind === "bottom";
        lastAnchor = pendingAnchor;
        markAllKnown();
        applyAnchor();
      },
    ),
  );
  onCleanup(() => saveAnchor(shownThread, lastAnchor));

  // New or changed rows: follow the bottom if the reader is there; otherwise
  // hold the row they are reading still.
  //
  // Older messages landing above the reader move everything below them down,
  // and that is taken out of the scroll position as a difference. Rows
  // appended below move nothing, so the difference is zero and nothing is
  // written.
  createEffect(
    on(
      items,
      (list, previous) => {
        if (!previous || previous.length === 0) markAllKnown();
        if (pendingAnchor) {
          applyAnchor();
          return;
        }
        if (followBottom) {
          setRange(bottomRange());
          queueMicrotask(pinBottom);
          return;
        }
        if (list.length === 0) return;
        keepViewAnchored();
        scheduleRangeUpdate();
      },
      { defer: true },
    ),
  );

  let rangeFrame = 0;
  // Whether the pending frame may re-pin the bottom. Only growth does that —
  // never a scroll the reader made, which is what they are trying to move.
  let rangePin = false;
  function scheduleRangeUpdate(pin = false) {
    rangePin ||= pin;
    if (rangeFrame) return;
    rangeFrame = requestAnimationFrame(() => {
      rangeFrame = 0;
      const pinning = rangePin;
      rangePin = false;
      if (pendingAnchor) return;
      setRange(followBottom ? bottomRange() : rangeFromScroll());
      if (followBottom && pinning) pinBottom();
      lastAnchor = captureAnchor();
      viewAnchor = readViewAnchor();
      updateActiveRow();
    });
  }

  /** Last scroll position seen, to tell the reader's direction. */
  let lastScrollTop = 0;

  function onScroll() {
    const el = scrollRef;
    if (!el) return;
    // Any move upwards unsticks the view, however small. Deciding this on
    // "near the bottom" alone meant the 80px sticky zone swallowed every
    // short scroll: the reader moved up a notch and was pulled straight back,
    // which on a chat with less than a screen of scrollback is a chat that
    // cannot be scrolled at all.
    const movedUp = el.scrollTop < lastScrollTop - 1;
    lastScrollTop = el.scrollTop;
    followBottom = movedUp ? false : isNearScrollBottom(el);
    scheduleRangeUpdate();
  }

  // The message column as a whole: content can grow without any row being
  // added or removed (an image finishing, a card expanding), and a reader at
  // the bottom should stay there. Created before the row observer so it is the
  // first observer this component makes.
  const columnObserver =
    typeof ResizeObserver === "undefined"
      ? null
      : new ResizeObserver(() => {
          if (followBottom && !pendingAnchor) pinBottom();
          scheduleRangeUpdate(true);
        });
  // Each mounted row, so the virtual window knows its real height: streaming
  // text, an expanded tool card, an image that loads, wrapping after a resize.
  // Heights include margins, which is what the spacers stand in for.
  const rowObserver =
    typeof ResizeObserver === "undefined"
      ? null
      : new ResizeObserver((entries) => {
          const h = heights();
          let changed = false;
          for (const entry of entries ?? []) {
            const row = rowOf.get(entry.target);
            if (!row || !entry.target.isConnected) continue;
            const height = outerHeight(entry.target, entry.borderBoxSize?.[0]?.blockSize);
            if (h.set(row, height)) changed = true;
          }
          if (!changed) return;
          setHeightsVersion((v) => v + 1);
          // A row above the viewport turning out taller than its estimate
          // pushes everything below it down, and the reader with it: left
          // alone that walks the view towards the top of the thread, a row at
          // a time, for as long as someone keeps scrolling. Take the
          // difference out of the scroll position — never a destination, so
          // this cannot align the view to anything or land it at zero.
          if (followBottom && !pendingAnchor) pinBottom();
          else keepViewAnchored();
          scheduleRangeUpdate(true);
        });
  onCleanup(() => {
    rowObserver?.disconnect();
    columnObserver?.disconnect();
    if (rangeFrame) cancelAnimationFrame(rangeFrame);
  });

  function rowRef(row: ArchcarProjectionItem) {
    return (el: HTMLElement) => {
      rowOf.set(el, row);
      rowEls.set(row.id, el);
      if (knownIds.has(row.id)) el.setAttribute("data-row-settled", "");
      else knownIds.add(row.id);
      rowObserver?.observe(el);
      onCleanup(() => {
        rowObserver?.unobserve(el);
        if (rowEls.get(row.id) === el) rowEls.delete(row.id);
      });
    };
  }

  onMount(() => {
    if (messagesRef) gap = parseFloat(getComputedStyle(messagesRef).rowGap || "0") || 0;
    if (gap) setHeightsVersion((v) => v + 1);
    if (messagesRef) columnObserver?.observe(messagesRef);
  });

  // Content can grow inside rows that are already mounted (a streaming reply),
  // which no row count sees; this is what keeps the view pinned through a turn.
  const scrollSignal = createMemo(
    () =>
      `${generation()}|${pendingPlan()?.id ?? ""}|` +
      timelineScrollSignature(mountedRows(), nested().childrenOf),
  );
  createEffect(
    on(scrollSignal, () => {
      if (!followBottom || pendingAnchor) return;
      queueMicrotask(pinBottom);
    }),
  );

  // ── Show earlier messages (last resort) ────────────────────────────────────
  // Everything fetched is already reachable by scrolling, so this appears only
  // when the daemon holds more than the projection window asked for.
  function revealOlder() {
    lastAnchor = captureAnchor();
    followBottom = false;
    expandThreadProjection(props.threadId);
  }

  // ── Message rail ───────────────────────────────────────────────────────────
  function updateActiveRow() {
    const el = scrollRef;
    if (!el || items().length === 0) {
      setActiveRowIndex(-1);
      return;
    }
    const top = el.scrollTop - origin;
    // The reader is "in" the message a little below the top edge, not one that
    // has scrolled almost entirely out of view.
    setActiveRowIndex(rowAt(offsets(), Math.max(0, top + Math.min(120, el.clientHeight / 4))));
  }
  const marks = createMemo(() => userMarks(items()));
  const activeMarkId = createMemo<string | null>(() => {
    const index = activeRowIndex();
    const list = items();
    if (index < 0 || list.length === 0) return null;
    for (let i = Math.min(index, list.length - 1); i >= 0; i--) {
      if (list[i].render_class === "user_chat") return list[i].id;
    }
    return null;
  });

  function jumpToMessage(markId: string) {
    pendingAnchor = { kind: "row", id: markId, offset: 0 };
    followBottom = false;
    applyAnchor();
  }

  // ── Find in chat ───────────────────────────────────────────────────────────
  // The column is virtualized, so the browser's own find would see a viewport
  // of rows out of thousands. This searches the thread's projection instead —
  // every fetched row, mounted or not, including rows nested inside an Agent
  // card — and scrolls the match into view through the same anchor path a
  // rail jump uses. History the daemon still holds is pulled in a page at a
  // time while the search runs, so a term that only appears in the first turn
  // of a long chat is still found.
  const [findQuery, setFindQuery] = createSignal("");
  const [matchIndex, setMatchIndex] = createSignal(-1);
  const [activeMatchRow, setActiveMatchRow] = createSignal<string | null>(null);
  const findOpen = () => chatFindStore.open();
  const matches = createMemo<ChatMatch[]>(() =>
    findOpen() ? searchChatItems(displayableItems(), findQuery()) : [],
  );
  // Older history is only worth pulling while a search is actually running.
  const moreHistoryToSearch = () =>
    findOpen() && findQuery().trim().length > 0 && withheldOlder() > 0 && !expansionStalled;
  let expansionStalled = false;
  let lastFetchedCount = -1;

  createEffect(
    on([() => findQuery(), () => findOpen()], () => {
      expansionStalled = false;
      lastFetchedCount = -1;
    }),
  );

  // One page per projection arrival: each `expandThreadProjection` widens the
  // window and flushes a refetch, and the new rows land as a change to
  // `items`. If a page brings nothing new the daemon has no more to give.
  createEffect(
    on([() => fetchedTopLevelCount(), () => moreHistoryToSearch()], ([fetched, wanted]) => {
      if (!wanted) return;
      if (fetched === lastFetchedCount) {
        expansionStalled = true;
        return;
      }
      lastFetchedCount = fetched;
      expandThreadProjection(props.threadId);
    }),
  );

  function showMatch(index: number) {
    const match = matches()[index];
    setMatchIndex(index);
    if (!match) {
      setActiveMatchRow(null);
      return;
    }
    setActiveMatchRow(match.anchorId);
    // `waitForRow`: the match may be in a page that is still being fetched, in
    // which case the jump lands when the row arrives.
    pendingAnchor = {
      kind: "row",
      id: match.anchorId,
      offset: -FIND_MATCH_TOP_GAP_PX,
      waitForRow: true,
    };
    followBottom = false;
    applyAnchor();
  }

  function stepToMatch(delta: number) {
    const list = matches();
    if (list.length === 0) return;
    showMatch(stepMatch(matchIndex(), list.length, delta));
  }

  // Typing re-searches: keep the reader near where they are rather than
  // throwing them to the top of the thread on every keystroke.
  createEffect(
    on(matches, (list, previous) => {
      if (list.length === 0) {
        setMatchIndex(-1);
        setActiveMatchRow(null);
        return;
      }
      const held = matchIndex() >= 0 ? previous?.[matchIndex()] : undefined;
      const stillThere = held ? list.findIndex((m) => m.id === held.id) : -1;
      showMatch(stillThere >= 0 ? stillThere : matchNearestPosition(list, Math.max(0, activeRowIndex())));
    }),
  );

  // The highlight is put on the row element rather than passed down, so a row
  // scrolling out of the window and back keeps nothing stale.
  createEffect(() => {
    const id = activeMatchRow();
    mountedRows();
    heightsVersion();
    const col = messagesRef;
    if (!col) return;
    queueMicrotask(() => {
      for (const el of col.querySelectorAll(".chat-row-find-active")) {
        el.classList.remove("chat-row-find-active");
      }
      if (id == null) return;
      col.querySelector(`[data-row-id="${CSS.escape(id)}"]`)?.classList.add("chat-row-find-active");
    });
  });

  function closeFind() {
    chatFindStore.close();
    setFindQuery("");
    setMatchIndex(-1);
    setActiveMatchRow(null);
  }

  return (
    <div class="chat-timeline">
      <Show when={findOpen()}>
        <FindInChat
          query={findQuery()}
          current={matchIndex()}
          total={matches().length}
          searching={moreHistoryToSearch()}
          focusRequest={chatFindStore.focusRequest()}
          onQuery={setFindQuery}
          onStep={stepToMatch}
          onClose={closeFind}
        />
      </Show>
      <div class="chat-timeline-scroll" ref={scrollRef} onScroll={onScroll}>
        <div class="chat-messages" ref={messagesRef}>
          <Show
            when={!showsNewChatIntro(items().length, pendingPlan() != null)}
            fallback={
              props.intro ? props.intro() : <NewChatIntro workspace={props.workspace} threadId={props.threadId} />
            }
          >
            <Show when={withheldOlder() > 0}>
              <button class="chat-timeline-reveal-older" onClick={revealOlder}>
                Show earlier messages ({withheldOlder()})
              </button>
            </Show>
            <Show when={topPad() > 0}>
              <div
                class="chat-virtual-spacer"
                data-virtual-top=""
                data-virtual-prev={spacerPrev()}
                aria-hidden="true"
                style={{ height: `${topPad()}px` }}
              />
            </Show>
            <For each={mountedRows()}>
              {(item) => (
                <TimelineItem
                  item={item}
                  agentIdle={agentIdle()}
                  sessionAlive={sessionAlive()}
                  childrenOf={nested().childrenOf}
                  threadId={props.threadId}
                  workspace={props.workspace}
                  files={workspaceFiles() ?? []}
                  forkable={forkableItems().has(item.id)}
                  rowRef={rowRef(item)}
                />
              )}
            </For>
            <Show when={bottomPad() > 0}>
              <div class="chat-virtual-spacer" aria-hidden="true" style={{ height: `${bottomPad()}px` }} />
            </Show>
          </Show>
          {/* A proposed plan is a message in the conversation, not chrome bolted
              above the composer: it belongs in the scrollback where it can be
              read back later, and it carries its own actions. */}
          <Show when={pendingPlan()}>
            {(rec) => <PlanCard rec={rec()} workspace={props.workspace} />}
          </Show>
          {/* Last child of the message column, so it always trails the newest
              message rather than floating in fixed chrome. Inside the scroller,
              so the existing follow-bottom behaviour keeps it in view. */}
          <Show when={showsGenerationLoader(generation())}>
            <DotGridLoader class="chat-generation-loader" label={generationLabel(generation(), slowStart())} />
          </Show>
        </div>
      </div>
      <MessageRail
        marks={marks()}
        total={items().length}
        activeMarkId={activeMarkId()}
        onJump={jumpToMessage}
      />
    </div>
  );
}
