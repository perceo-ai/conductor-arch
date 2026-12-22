import type { ArchcarProjectionItem } from "@/bridge/protocol";
import { isRenderableClass } from "./chatFormat";
import { isLiveBackgroundAgent } from "./chatBusy";

// Assistant answer text only renders once finalized to avoid partial markdown
// churn. Reasoning/thinking and command/tool cards render live so the user can
// see what the agent is doing mid-turn.
const TEXT_FINALIZED_ONLY = new Set(["assistant_chat"]);

/**
 * Drop the assistant message a pending plan was lifted from.
 *
 * A codex plan is not a message the agent sent in addition to its answer — it
 * *is* the answer. `raise_codex_plan_approval` copies `latest_assistant_text`
 * into the interaction's `detail`, so the same markdown is stored twice, and
 * rendering the card next to its source shows the plan twice.
 *
 * Matching on content rather than on an id is what makes this safe for both
 * providers: Claude builds its plan from the `ExitPlanMode` tool input rather
 * than from the transcript, so usually nothing matches and nothing is dropped.
 *
 * Only the newest match goes — an agent that genuinely repeated itself said
 * both things, and only the last one became the card. Once the plan resolves
 * the card disappears and the message takes its place in the scrollback, so
 * the plan is never absent and never doubled.
 */
export function withoutPlanSource(
  items: ArchcarProjectionItem[],
  planDetail: string | null | undefined,
): ArchcarProjectionItem[] {
  const plan = planDetail?.trim();
  if (!plan) return items;
  for (let i = items.length - 1; i >= 0; i -= 1) {
    const item = items[i];
    if (item.render_class !== "assistant_chat") continue;
    if (item.body.trim() !== plan) continue;
    return [...items.slice(0, i), ...items.slice(i + 1)];
  }
  return items;
}

/**
 * Whether the "new chat" intro belongs on screen.
 *
 * Not simply "no items": `withoutPlanSource` can empty the list on a thread
 * whose only assistant message became the plan card, and a chat holding a plan
 * awaiting approval is the opposite of a new one.
 */
export function showsNewChatIntro(itemCount: number, hasPendingPlan: boolean): boolean {
  return itemCount === 0 && !hasPendingPlan;
}

/**
 * Select the final assistant message in each completed user turn.
 *
 * A following user message proves the previous turn ended. The newest turn is
 * forkable only once the shared generation state says the agent is idle.
 */
export function forkableTurnEndIds(
  items: ArchcarProjectionItem[],
  currentTurnComplete: boolean,
  projectionLeadingUserTurn = false,
): Set<string> {
  const ids = new Set<string>();
  let inUserTurn = projectionLeadingUserTurn;
  let candidate: ArchcarProjectionItem | undefined;

  for (const item of items) {
    if (item.render_class === "user_chat") {
      if (candidate) ids.add(candidate.id);
      inUserTurn = true;
      candidate = undefined;
      continue;
    }
    if (
      inUserTurn &&
      item.render_class === "assistant_chat" &&
      item.stream_state === "complete" &&
      item.timeline_seq != null
    ) {
      candidate = item;
    }
  }

  if (currentTurnComplete && candidate) ids.add(candidate.id);
  return ids;
}

export function isDisplayableTimelineItem(item: ArchcarProjectionItem): boolean {
  // Strict allowlist (GTK parity): only known text + inline-event classes render;
  // anything else is ditched rather than shown as a raw event.
  if (!isRenderableClass(item.render_class)) return false;
  if (TEXT_FINALIZED_ONLY.has(item.render_class)) {
    return item.stream_state === "complete";
  }
  return true;
}

/**
 * How many of a thread's newest top-level rows the renderer asks the daemon
 * for, and therefore how far back a chat can be scrolled before
 * "Show earlier messages" appears.
 *
 * This used to also be the number of rows kept in the DOM, because every row
 * renders its body (`renderMarkdown` into `innerHTML`) and a 4000-event thread
 * mounting ~3200 rows scrolled at ~21fps. The timeline is now virtualized, so
 * the DOM costs a viewport rather than a thread and no longer sets this
 * number — what remains is the cost of fetching and holding the rows, which is
 * why it is a window at all rather than the whole projection.
 *
 * 2,000 top-level rows is roughly 300-600 turns of a tool-heavy chat. See
 * `desktop/scripts/perf/long-chat-bench.mjs` for the measurements behind it.
 */
export const TIMELINE_WINDOW_SIZE = 2000;

/** How many older rows each "Show earlier messages" adds to the request. */
export const TIMELINE_WINDOW_STEP = 2000;

export interface TimelineWindow<T> {
  visible: T[];
  /** Rows older than the window, still in the thread but not in the DOM. */
  hidden: number;
}

/** The newest `visibleCount` rows, plus how many older ones are withheld. */
export function timelineWindow<T>(items: T[], visibleCount: number): TimelineWindow<T> {
  const count = Math.max(0, visibleCount);
  if (items.length <= count) return { visible: items, hidden: 0 };
  return { visible: items.slice(items.length - count), hidden: items.length - count };
}

/**
 * How many of a subagent's rows an open Agent card mounts. The top-level
 * window does not reach inside a card: a subagent that ran 300 tools mounted
 * all 300 rows the moment it was opened. Like the timeline, the card keeps the
 * newest rows — while the subagent runs, that is where its work arrives.
 */
export const NESTED_WINDOW_SIZE = 50;

/** How many older subagent rows each "show earlier" reveals. */
export const NESTED_WINDOW_STEP = 50;

/**
 * Whether a card should read as still running.
 *
 * An interrupted turn leaves its tool cards marked running, so once the agent
 * is idle they stop spinning. A background task is the exception: it outlives
 * the turn that started it, and keeps running for as long as the session does.
 * That includes a backgrounded subagent's `Agent` tool card, which the daemon
 * folds the task card into: it is the row the user watches while the subagent
 * works, and the same rows `activeSubagentCount` keeps the chat busy for.
 */
export function showsRunning(
  item: ArchcarProjectionItem,
  agent: { idle: boolean; sessionAlive: boolean },
): boolean {
  if (item.status !== "running") return false;
  if (item.render_class === "background_card" || isLiveBackgroundAgent(item)) return agent.sessionAlive;
  return !agent.idle;
}

/** The timeline split into top-level rows and the rows nested under each. */
export interface NestedTimeline {
  top: ArchcarProjectionItem[];
  childrenOf: Map<string, ArchcarProjectionItem[]>;
}

/**
 * Put each item under the card that spawned it. A subagent's conversation
 * streams inline with the main one; flat, its tool calls interleave with the
 * parent's and its report reads like the main agent talking. An item whose
 * parent is not in the list (filtered out, or not arrived yet) stays top-level
 * rather than disappearing.
 */
export function nestTimelineItems(items: ArchcarProjectionItem[]): NestedTimeline {
  const ids = new Set(items.map((item) => item.id));
  const top: ArchcarProjectionItem[] = [];
  const childrenOf = new Map<string, ArchcarProjectionItem[]>();
  for (const item of items) {
    const parent = item.parent_id;
    if (parent && parent !== item.id && ids.has(parent)) {
      const siblings = childrenOf.get(parent);
      if (siblings) siblings.push(item);
      else childrenOf.set(parent, [item]);
    } else {
      top.push(item);
    }
  }
  return { top, childrenOf };
}

/**
 * What the chat's follow-bottom watches: every visible row and, recursively,
 * the rows nested under it. Counting children alone missed a nested row that
 * grew in place (a subagent's command streaming output inside an open Agent
 * card), so the reader stopped being kept at the latest output.
 */
export function timelineScrollSignature(
  visible: ArchcarProjectionItem[],
  childrenOf: Map<string, ArchcarProjectionItem[]>,
): string {
  const parts: string[] = [];
  const visit = (item: ArchcarProjectionItem) => {
    parts.push(`${item.id}:${item.status}:${item.stream_state}:${item.body.length}`);
    for (const child of childrenOf.get(item.id) ?? []) visit(child);
  };
  for (const item of visible) visit(item);
  return parts.join("|");
}
