import { batch } from "solid-js";
import { createStore, produce, reconcile, unwrap } from "solid-js/store";
import type {
  ArchcarMessage,
  ArchcarProjectionItem,
  ChatSnapshot,
  QueuedArchcarInput,
  SessionKind,
} from "@/bridge/protocol";
import { recordUpdate } from "./metrics";

// Keyed chat store. The heart of the "full control of rerenders" design: chat
// data is keyed by thread id, and every mutation writes the NARROWEST path
// possible. A streaming token for thread 7 touches exactly one text node; other
// threads and other slices of thread 7 never re-run.
//
// This mirrors the intent of refresh.rs (WorkspaceChatMessagesChanged /
// ChatMessageAppended / provider-event delta upsert-by-identity) but expressed as
// path-scoped store writes instead of callback fanout.

export type ChatUiPhase =
  | { kind: "ready" }
  | { kind: "creating"; provider: SessionKind }
  | { kind: "starting"; provider: SessionKind }
  | { kind: "draining"; provider: SessionKind }
  | { kind: "failed"; message: string };

export interface ChatSlice {
  messages: ArchcarMessage[];
  pendingMessages: ArchcarMessage[];
  // projected timeline items (built in core, keyed by id for delta reconcile).
  // Only the newest window is fetched — see `projectionTotal`.
  projection: ArchcarProjectionItem[];
  /// Top-level rows the daemon holds for this thread, which is more than
  /// `projection` holds whenever the pull was windowed. The timeline needs it
  /// to say how many earlier rows are still there to ask for.
  projectionTotal: number;
  projectionActiveSubagents: number | undefined;
  projectionLeadingUserTurn: boolean;
  queue: QueuedArchcarInput[];
  session: { session_id: number; status: string; runtime_state: string; ready: boolean } | null;
  phase: ChatUiPhase;
  completedTurnAttention: boolean;
  /// The chat is planning rather than building.
  planMode: boolean;
  planPath: string | null;
  /// The thread is opted into asking before tool calls (as opposed to bypass).
  approvalMode: boolean;
}

function emptySlice(): ChatSlice {
  return {
    messages: [],
    pendingMessages: [],
    projection: [],
    projectionTotal: 0,
    projectionActiveSubagents: undefined,
    projectionLeadingUserTurn: false,
    queue: [],
    session: null,
    phase: { kind: "ready" },
    completedTurnAttention: false,
    planMode: false,
    planPath: null,
    approvalMode: false,
  };
}

export function timelineItemsForSlice(s: ChatSlice): ArchcarProjectionItem[] {
  const base: ArchcarProjectionItem[] =
    s.projection.length > 0
      ? s.projection
      : s.messages.map(messageToProjectionItem);
  const pending = s.pendingMessages.map(messageToProjectionItem);
  return [...base, ...pending];
}

function messageToProjectionItem(m: { id: number; role: string; content: string }): ArchcarProjectionItem {
  return {
    id: `msg-${m.id}`,
    sequence: m.id,
    render_class: m.role === "user" ? "user_chat" : m.role === "system" ? "status_card" : "assistant_chat",
    role_label: m.role,
    title: "",
    body: m.content,
    status: m.id < 0 ? "pending" : "complete",
    stream_state: m.id < 0 ? "streaming" : "complete",
  };
}

const [chat, setChat] = createStore<Record<number, ChatSlice>>({});

function ensure(threadId: number) {
  if (!chat[threadId]) setChat(threadId, emptySlice());
}

export const chatStore = {
  /** Threads this renderer has state for — the ones a resync has to re-pull. */
  threadIds(): number[] {
    return Object.keys(chat).map(Number);
  },

  /** Reactive read of a thread slice (creates an empty one on first access). */
  slice(threadId: number): ChatSlice {
    ensure(threadId);
    return chat[threadId];
  },

  /** Replace a thread from a full snapshot. Uses reconcile so unchanged rows keep
   *  their identity and do not re-render. */
  applySnapshot(snap: ChatSnapshot) {
    ensure(snap.thread_id);
    const pendingMessages = retirePersistedPendingMessages(
      chat[snap.thread_id]?.pendingMessages ?? [],
      chat[snap.thread_id]?.messages ?? [],
      snap.messages,
    );
    // The message list goes through the keyed fast path; the rest of the
    // slice is small and reconciled whole. One batch, so a pending bubble is
    // never retired a frame before its persisted message appears.
    batch(() => {
      setChat(
        snap.thread_id,
        reconcile(
          {
            messages: chat[snap.thread_id].messages,
            pendingMessages,
            projection: chat[snap.thread_id]?.projection ?? [],
            projectionTotal: chat[snap.thread_id]?.projectionTotal ?? 0,
            projectionActiveSubagents: chat[snap.thread_id]?.projectionActiveSubagents,
            projectionLeadingUserTurn: chat[snap.thread_id]?.projectionLeadingUserTurn ?? false,
            queue: snap.queued_inputs,
            session: snap.live_session
              ? {
                  session_id: snap.live_session.session_id,
                  status: snap.live_session.status,
                  runtime_state: snap.live_session.runtime_state,
                  ready: snap.live_session.ready,
                }
              : null,
            phase: chat[snap.thread_id]?.phase ?? { kind: "ready" },
            completedTurnAttention: chat[snap.thread_id]?.completedTurnAttention ?? false,
            planMode: chat[snap.thread_id]?.planMode ?? false,
            planPath: chat[snap.thread_id]?.planPath ?? null,
            approvalMode: (snap.approval_mode ?? null) !== null,
          },
          { key: "id", merge: false },
        ),
      );
      if (!patchKeyedList(snap.thread_id, "messages", snap.messages)) {
        setChat(snap.thread_id, "messages", reconcile(snap.messages, { key: "id", merge: false }));
      }
    });
    recordUpdate(`chat.snapshot.${snap.thread_id}`);
  },

  /** Reconcile just the message list (keyed by id → only new/changed rows render). */
  setMessages(threadId: number, messages: ArchcarMessage[]) {
    ensure(threadId);
    if (!patchKeyedList(threadId, "messages", messages)) {
      setChat(threadId, "messages", reconcile(messages, { key: "id", merge: true }));
    }
    recordUpdate(`chat.messages.${threadId}`);
  },

  /**
   * Replace the projected timeline (keyed by id → only changed items render).
   *
   * `total` is the daemon's count of top-level rows for the whole thread, which
   * exceeds what `items` carries when the pull asked for a window.
   */
  setProjection(threadId: number, items: ArchcarProjectionItem[], total?: number, activeSubagents?: number, leadingUserTurn?: boolean) {
    ensure(threadId);
    if (!patchKeyedList(threadId, "projection", items)) {
      setChat(threadId, "projection", reconcile(items, { key: "id", merge: true }));
    }
    if (total != null) setChat(threadId, "projectionTotal", total);
    setChat(threadId, "projectionActiveSubagents", activeSubagents);
    setChat(threadId, "projectionLeadingUserTurn", leadingUserTurn ?? false);
    recordUpdate(`chat.projection.${threadId}`);
  },

  setQueue(threadId: number, queue: QueuedArchcarInput[]) {
    ensure(threadId);
    setChat(threadId, "queue", reconcile(queue, { key: "id", merge: true }));
    recordUpdate(`chat.queue.${threadId}`);
  },

  setSession(threadId: number, session: ChatSlice["session"]) {
    ensure(threadId);
    setChat(threadId, "session", session);
    recordUpdate(`chat.session.${threadId}`);
  },

  setPhase(threadId: number, phase: ChatUiPhase) {
    ensure(threadId);
    // reconcile, not a plain write: a plain store write merges keys, so a
    // "failed" phase's message would survive into the next phase and keep a
    // stale error on screen.
    setChat(threadId, "phase", reconcile(phase));
    recordUpdate(`chat.phase.${threadId}`);
  },

  setPlanMode(threadId: number, planMode: boolean) {
    ensure(threadId);
    setChat(threadId, "planMode", planMode);
    recordUpdate(`chat.planMode.${threadId}`);
  },

  setPlanPath(threadId: number, planPath: string | null) {
    ensure(threadId);
    setChat(threadId, "planPath", planPath);
    recordUpdate(`chat.planPath.${threadId}`);
  },

  setApprovalMode(threadId: number, approvalMode: boolean) {
    ensure(threadId);
    setChat(threadId, "approvalMode", approvalMode);
    recordUpdate(`chat.approvalMode.${threadId}`);
  },

  setCompletedTurnAttention(threadId: number, value: boolean) {
    ensure(threadId);
    setChat(threadId, "completedTurnAttention", value);
    recordUpdate(`chat.completedTurnAttention.${threadId}`);
  },

  /** A session process exited — clear it from whichever thread owned it so the
   *  running/busy indicators don't get stuck on. Returns the threads touched. */
  markSessionExited(sessionId: number): number[] {
    const touched: number[] = [];
    for (const key of Object.keys(chat)) {
      const threadId = Number(key);
      if (chat[threadId]?.session?.session_id === sessionId) {
        setChat(threadId, "session", null);
        recordUpdate(`chat.sessionExited.${threadId}`);
        touched.push(threadId);
      }
    }
    return touched;
  },

  /** Local optimistic append (before the durable event arrives). */
  optimisticAppend(threadId: number, message: ArchcarMessage) {
    ensure(threadId);
    setChat(
      threadId,
      "pendingMessages",
      produce((list) => {
        list.push(message);
      }),
    );
    recordUpdate(`chat.optimisticAppend.${threadId}`);
  },

  removeOptimistic(threadId: number, messageId: number) {
    ensure(threadId);
    setChat(
      threadId,
      "pendingMessages",
      produce((list) => {
        const index = list.findIndex((m) => m.id === messageId);
        if (index >= 0) list.splice(index, 1);
      }),
    );
    recordUpdate(`chat.optimisticRemove.${threadId}`);
  },
};

/**
 * Fast path for the streaming shape of a refresh: the same rows in the same
 * order, with maybe a few changed in place and maybe new ones appended.
 *
 * `reconcile` over the whole list gets the same result, but it walks every row
 * through the store proxy to find that out — 3,000 rows cost ~5.7ms per tick,
 * and a streaming turn ticks four times a second for every open chat. Comparing
 * the raw rows is ~10x cheaper, and only the rows that differ are written, so
 * the DOM work is unchanged. Anything else (a row removed, reordered, or a
 * window that slid) returns false and the caller reconciles the whole list.
 */
function patchKeyedList<K extends "projection" | "messages">(
  threadId: number,
  key: K,
  next: ChatSlice[K],
): boolean {
  const prev = unwrap(chat[threadId])[key] as readonly { id: string | number }[];
  const rows = next as readonly { id: string | number }[];
  if (prev.length === 0 || rows.length < prev.length) return false;
  for (let i = 0; i < prev.length; i += 1) {
    if (prev[i].id !== rows[i].id) return false;
  }
  // Writes go through an untyped setter: the path is generic over the two
  // keyed lists, which Solid's setter overloads cannot express.
  const set = setChat as unknown as (...path: unknown[]) => void;
  batch(() => {
    for (let i = 0; i < prev.length; i += 1) {
      if (!plainEqual(prev[i], rows[i])) {
        set(threadId, key, i, reconcile(rows[i], { key: "id", merge: true }));
      }
    }
    if (rows.length > prev.length) {
      const appended = rows.slice(prev.length);
      set(threadId, key, produce((list: unknown[]) => void list.push(...appended)));
    }
  });
  return true;
}

/** Structural equality for JSON-shaped RPC data. */
function plainEqual(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (typeof a !== "object" || typeof b !== "object" || a === null || b === null) return false;
  if (Array.isArray(a)) {
    if (!Array.isArray(b) || a.length !== b.length) return false;
    for (let i = 0; i < a.length; i += 1) if (!plainEqual(a[i], b[i])) return false;
    return true;
  }
  if (Array.isArray(b)) return false;
  const ak = Object.keys(a);
  if (ak.length !== Object.keys(b).length) return false;
  for (const k of ak) {
    if (!plainEqual((a as Record<string, unknown>)[k], (b as Record<string, unknown>)[k])) return false;
  }
  return true;
}

function retirePersistedPendingMessages(
  pending: ArchcarMessage[],
  previousMessages: ArchcarMessage[],
  nextMessages: ArchcarMessage[],
): ArchcarMessage[] {
  const previous = userBodyCounts(previousMessages);
  const next = userBodyCounts(nextMessages);
  const newlyPersisted = new Map<string, number>();
  for (const [body, count] of next) {
    const delta = count - (previous.get(body) ?? 0);
    if (delta > 0) newlyPersisted.set(body, delta);
  }
  return pending.filter((message) => {
    if (message.role !== "user") return true;
    const count = newlyPersisted.get(message.content) ?? 0;
    if (count <= 0) return true;
    newlyPersisted.set(message.content, count - 1);
    return false;
  });
}

function userBodyCounts(messages: ArchcarMessage[]): Map<string, number> {
  const counts = new Map<string, number>();
  for (const message of messages) {
    if (message.role !== "user") continue;
    counts.set(message.content, (counts.get(message.content) ?? 0) + 1);
  }
  return counts;
}
