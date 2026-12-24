// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { render } from "solid-js/web";
import type { ArchcarProjectionItem } from "@/bridge/protocol";

/**
 * Render budget for a streaming turn.
 *
 * While an agent streams, every refresh tick re-pulls the projection and
 * reconciles it into the real chat store, and usually only the newest row has
 * changed. The rows already on screen must not redo their work for it: each
 * mounted row re-deriving its nested children, delegation state and action
 * count on every tick made a streaming turn cost the whole visible window per
 * token. These counters are per-row reactive work, so the bound is "a few per
 * tick", not "one per mounted row per tick".
 */

const counts = { carriesSubagentWork: 0, renderMarkdown: 0, showsRunning: 0 };

vi.mock("@/lib/chatFormat", async (importOriginal) => {
  const real = await importOriginal<typeof import("@/lib/chatFormat")>();
  return {
    ...real,
    carriesSubagentWork: (nested: Parameters<typeof real.carriesSubagentWork>[0]) => {
      counts.carriesSubagentWork += 1;
      return real.carriesSubagentWork(nested);
    },
  };
});
vi.mock("@/lib/markdown", async (importOriginal) => {
  const real = await importOriginal<typeof import("@/lib/markdown")>();
  return {
    ...real,
    renderMarkdown: (text: string) => {
      counts.renderMarkdown += 1;
      return real.renderMarkdown(text);
    },
  };
});
vi.mock("@/lib/timeline", async (importOriginal) => {
  const real = await importOriginal<typeof import("@/lib/timeline")>();
  return {
    ...real,
    showsRunning: (...args: Parameters<typeof real.showsRunning>) => {
      counts.showsRunning += 1;
      return real.showsRunning(...args);
    },
  };
});

// The real keyed chat and interactions stores; only the RPC side is stubbed.
vi.mock("@/store", async () => {
  const { chatStore } = await import("@/store/chat");
  const { interactionsStore } = await import("@/store/interactions");
  return { chatStore, interactionsStore, expandThreadProjection: vi.fn() };
});
vi.mock("@/lib/workspaceFiles", () => ({ loadWorkspaceFiles: async () => [] }));
vi.mock("./NewChatIntro", () => ({ NewChatIntro: () => <div /> }));
vi.mock("./MessageActions", () => ({ TurnForkAction: () => <span class="fork" /> }));
vi.mock("./Interactions", () => ({ PlanCard: () => <div /> }));

if (!Element.prototype.scrollTo) Element.prototype.scrollTo = () => {};

const { Timeline } = await import("./Timeline");
const { chatStore } = await import("@/store/chat");

const ROWS = 3000;
const UPDATES = 200;

/** A fresh projection as one RPC answer delivers it: new objects every time. */
function projection(lastBody: string, threadId: number): ArchcarProjectionItem[] {
  const out: ArchcarProjectionItem[] = [];
  for (let i = 0; i < ROWS; i += 1) {
    const kind = i % 4;
    const last = i === ROWS - 1;
    out.push({
      id: `t${threadId}-${i}`,
      sequence: i,
      timeline_seq: i,
      render_class:
        last ? "command_card" : kind === 0 ? "user_chat" : kind === 1 ? "assistant_chat" : kind === 2 ? "command_card" : "reasoning_card",
      role_label: "assistant",
      title: last ? "Ran cargo test" : `row ${i}`,
      body: last ? lastBody : `body of row ${i} with **some** markdown`,
      status: last ? "running" : "complete",
      stream_state: last ? "streaming" : "complete",
    });
  }
  return out;
}

let dispose: (() => void) | undefined;
let host: HTMLDivElement | undefined;
afterEach(() => {
  dispose?.();
  host?.remove();
});

describe("Timeline render budget while streaming", () => {
  it("does per-row work only for the row that changed", () => {
    const threadId = 77;
    chatStore.setSession(threadId, { session_id: 1, status: "running", runtime_state: "busy", ready: false });
    chatStore.setProjection(threadId, projection("", threadId), ROWS, 0, false);
    host = document.createElement("div");
    document.body.appendChild(host);
    dispose = render(() => <Timeline threadId={threadId} workspace="ws" />, host);

    counts.carriesSubagentWork = 0;
    counts.renderMarkdown = 0;
    counts.showsRunning = 0;
    // Built up front so the timing below is the store + timeline only.
    const ticks: ArchcarProjectionItem[][] = [];
    let body = "";
    for (let n = 0; n < UPDATES; n += 1) {
      body += `line ${n}\n`;
      ticks.push(projection(body, threadId));
    }
    const started = performance.now();
    for (const tick of ticks) chatStore.setProjection(threadId, tick, ROWS, 0, false);
    const elapsed = performance.now() - started;
    // eslint-disable-next-line no-console
    console.info(
      `[render-budget] ${UPDATES} updates over ${ROWS} rows: ${elapsed.toFixed(0)}ms`,
      JSON.stringify(counts),
    );

    // The streamed row did reach the DOM.
    expect(host.textContent).toContain("Ran");
    expect(chatStore.slice(threadId).projection[ROWS - 1].body).toBe(body);
    // Budget: a handful of per-row recomputations per tick (the changed row),
    // never one per mounted row (150) per tick.
    expect(counts.renderMarkdown).toBe(0);
    expect(counts.carriesSubagentWork).toBeLessThanOrEqual(UPDATES * 2);
    expect(counts.showsRunning).toBeLessThanOrEqual(UPDATES * 2);
  });
});
