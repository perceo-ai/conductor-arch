// @vitest-environment jsdom
import { afterEach, describe, expect, it, onTestFinished, vi } from "vitest";
import { createSignal } from "solid-js";
import { render } from "solid-js/web";
import type { ArchcarProjectionItem, ProviderInteractionRecord } from "@/bridge/protocol";
import { estimateRowHeight } from "@/lib/virtualRows";

/**
 * Mounting the real component, not just its helpers.
 *
 * `withoutPlanSource` and `showsNewChatIntro` are unit-tested against arrays;
 * what those tests cannot see is whether Timeline actually renders. Solid
 * evaluates `createMemo` eagerly, so the memo that filters the plan's source
 * message out reads `pendingPlan` at construction time — declare `pendingPlan`
 * after it and the whole chat surface dies on a temporal-dead-zone
 * ReferenceError that no array test would ever catch.
 */

const PLAN_BODY = "## Step one\n\nDo the thing.";

let items: ArchcarProjectionItem[] = [];
let pending: ProviderInteractionRecord | null = null;
// Reactive, not a plain variable: a test that reassigns a captured object can
// only prove what the card renders at mount, and the bug worth catching here is
// a spinner that keeps spinning after the state it reads has changed.
const [session, setSession] = createSignal({ runtime_state: "ready", ready: true });
// A reactive feed for tests that change the thread after it is mounted, the
// way the store does while an agent streams. Null falls back to `items`.
const [liveItems, setLiveItems] = createSignal<ArchcarProjectionItem[] | null>(null);
const [rawProjection, setRawProjection] = createSignal<ArchcarProjectionItem[] | null>(null);
// What the daemon says the whole thread holds, which is more than was fetched
// whenever the pull was windowed.
const [projectionTotal, setProjectionTotal] = createSignal(0);
const [projectionLeadingUserTurn, setProjectionLeadingUserTurn] = createSignal(false);
const expandThreadProjection = vi.fn();

function projectionItem(over: Partial<ArchcarProjectionItem>): ArchcarProjectionItem {
  return {
    id: "x",
    sequence: 1,
    render_class: "assistant_chat",
    role_label: "assistant",
    title: "",
    body: "hi",
    status: "complete",
    stream_state: "complete",
    ...over,
  };
}

function planRecord(detail: string): ProviderInteractionRecord {
  return {
    id: "int-1",
    provider_key: "codex",
    workspace: "smoke",
    thread_id: 1,
    session_id: 1,
    kind: "plan_approval",
    title: "Plan ready for review",
    detail,
    questions: [],
    plan_path: ".context/plans/p.md",
    status: "pending",
  };
}

vi.mock("@/store", () => ({
  chatStore: {
    slice: () => ({
      get session() {
        return session();
      },
      phase: { kind: "ready" },
      queue: [],
      get projection() {
        return rawProjection() ?? liveItems() ?? items;
      },
      get projectionTotal() {
        return projectionTotal();
      },
      get projectionLeadingUserTurn() {
        return projectionLeadingUserTurn();
      },
    }),
  },
  expandThreadProjection,
  interactionsStore: { pending: () => pending },
  actions: { resolveInteraction: vi.fn(() => Promise.resolve()), revealPanel: vi.fn() },
}));
vi.mock("@/store/actions", () => ({
  actions: { resolveInteraction: vi.fn(() => Promise.resolve()), revealPanel: vi.fn() },
}));
vi.mock("@/store/chat", () => ({ timelineItemsForSlice: () => liveItems() ?? items }));
vi.mock("./NewChatIntro", () => ({
  NewChatIntro: () => <div class="new-chat-intro">new chat</div>,
}));

// jsdom implements no scrolling at all, and Timeline scrolls to the bottom on
// mount. Without this the component works but the rAF callback throws.
if (!Element.prototype.scrollTo) Element.prototype.scrollTo = () => {};

const { Timeline } = await import("./Timeline");
const { chatFindStore } = await import("@/store/chatFind");

let dispose: (() => void) | undefined;
let host: HTMLDivElement | undefined;

function mount(threadId = 1) {
  host = document.createElement("div");
  document.body.appendChild(host);
  dispose = render(() => <Timeline threadId={threadId} workspace="smoke" />, host);
  return host;
}

afterEach(() => {
  dispose?.();
  host?.remove();
  dispose = undefined;
  host = undefined;
  items = [];
  setLiveItems(null);
  setRawProjection(null);
  pending = null;
  setSession({ runtime_state: "ready", ready: true });
  setProjectionTotal(0);
  setProjectionLeadingUserTurn(false);
  expandThreadProjection.mockClear();
  chatFindStore.close();
  vi.unstubAllGlobals();
});

/** Records what Timeline observes, so a test can report a resize by hand. */
function stubResizeObserver() {
  const observed: { callback: () => void; targets: Element[]; disconnected: boolean }[] = [];
  vi.stubGlobal(
    "ResizeObserver",
    class {
      entry = { callback: () => {}, targets: [] as Element[], disconnected: false };
      constructor(callback: () => void) {
        this.entry.callback = callback;
        observed.push(this.entry);
      }
      observe(target: Element) {
        this.entry.targets.push(target);
      }
      unobserve() {}
      disconnect() {
        this.entry.disconnected = true;
      }
    },
  );
  return observed;
}

/** jsdom lays nothing out, so the scroller's size has to be stated. */
function setScrollMetrics(
  el: HTMLElement,
  metrics: { scrollTop: number; clientHeight: number; scrollHeight: number },
) {
  Object.defineProperty(el, "clientHeight", { configurable: true, value: metrics.clientHeight });
  Object.defineProperty(el, "scrollHeight", { configurable: true, value: metrics.scrollHeight });
  el.scrollTop = metrics.scrollTop;
}

describe("Timeline", () => {
  it("mounts", () => {
    items = [projectionItem({ id: "a", body: "hello" })];
    expect(mount().querySelector(".chat-timeline-scroll")).toBeTruthy();
  });

  it("shows a blocking hook as its own row, not as the person's message", () => {
    // Claude delivers hook feedback as a synthetic user record. Before core
    // gave it a card, this row was a user bubble nobody sent.
    items = [
      projectionItem({
        id: "hook",
        render_class: "hook_feedback_card",
        role_label: "hook",
        title: "Stop hook",
        body: "Record this work before finishing.",
      }),
    ];
    const el = mount();

    expect(el.querySelector(".chat-user-bubble")).toBeNull();
    expect(el.textContent).toContain("Stop hook");
  });

  describe("when the content grows without a new message", () => {
    async function mountScroller() {
      const observed = stubResizeObserver();
      items = [projectionItem({ id: "a", body: "hello" })];
      const el = mount().querySelector<HTMLElement>(".chat-timeline-scroll")!;
      // Let the scrolls queued at mount land before watching for new ones.
      await new Promise((resolve) => requestAnimationFrame(resolve));
      const scrollTo = vi.fn();
      el.scrollTo = scrollTo as unknown as typeof el.scrollTo;
      return { el, scrollTo, observed };
    }

    it("stays on the bottom when the reader was following it", async () => {
      const { el, scrollTo, observed } = await mountScroller();
      expect(observed[0]?.targets).toEqual([el.querySelector(".chat-messages")]);
      setScrollMetrics(el, { scrollTop: 600, clientHeight: 300, scrollHeight: 900 });
      el.dispatchEvent(new Event("scroll"));

      // An image finished loading: taller content, no new message, no scroll.
      setScrollMetrics(el, { scrollTop: 600, clientHeight: 300, scrollHeight: 1400 });
      observed[0].callback();

      expect(scrollTo).toHaveBeenCalledWith({ top: 1100, behavior: "instant" });
    });

    it("stays pinned when a second image lands before the first scroll settles", async () => {
      const { el, observed } = await mountScroller();
      // What the browser does here: `.chat-timeline-scroll` sets `scroll-behavior:
      // smooth`, so anything but "instant" starts an animation, and its scroll
      // events report the positions on the way there.
      el.scrollTo = ((options: ScrollToOptions) => {
        const target = options.top ?? 0;
        el.scrollTop =
          options.behavior === "instant" ? target : el.scrollTop + (target - el.scrollTop) / 2;
        el.dispatchEvent(new Event("scroll"));
      }) as typeof el.scrollTo;
      setScrollMetrics(el, { scrollTop: 600, clientHeight: 300, scrollHeight: 900 });
      el.dispatchEvent(new Event("scroll"));

      setScrollMetrics(el, { scrollTop: el.scrollTop, clientHeight: 300, scrollHeight: 1400 });
      observed[0].callback();
      setScrollMetrics(el, { scrollTop: el.scrollTop, clientHeight: 300, scrollHeight: 1900 });
      observed[0].callback();

      expect(el.scrollTop).toBe(1600);
    });

    it("leaves a reader who scrolled up where they are", async () => {
      const { el, scrollTo, observed } = await mountScroller();
      setScrollMetrics(el, { scrollTop: 100, clientHeight: 300, scrollHeight: 900 });
      el.dispatchEvent(new Event("scroll"));

      setScrollMetrics(el, { scrollTop: 100, clientHeight: 300, scrollHeight: 1400 });
      observed[0].callback();

      expect(scrollTo).not.toHaveBeenCalled();
    });

    it("stops observing when the timeline goes away", async () => {
      const { observed } = await mountScroller();

      dispose?.();
      dispose = undefined;

      expect(observed[0].disconnected).toBe(true);
    });
  });

  it("renders the plan once when the card was lifted from the last message", () => {
    items = [
      projectionItem({ id: "a", body: "on it" }),
      projectionItem({ id: "b", body: PLAN_BODY }),
    ];
    pending = planRecord(PLAN_BODY);
    const el = mount();
    expect(el.querySelectorAll(".chat-plan-card")).toHaveLength(1);
    // The message it came from is gone, so "Step one" appears exactly once.
    expect(el.textContent!.split("Step one").length - 1).toBe(1);
  });

  it("keeps the message once the plan is no longer pending", () => {
    items = [projectionItem({ id: "b", body: PLAN_BODY })];
    pending = null;
    const el = mount();
    expect(el.querySelector(".chat-plan-card")).toBeNull();
    expect(el.textContent).toContain("Step one");
  });

  it("does not fall back to the new-chat intro when the only message became the card", () => {
    items = [projectionItem({ id: "b", body: PLAN_BODY })];
    pending = planRecord(PLAN_BODY);
    const el = mount();
    expect(el.querySelector(".new-chat-intro")).toBeNull();
    expect(el.querySelector(".chat-plan-card")).toBeTruthy();
  });

  it("still shows the intro on a genuinely empty thread", () => {
    const el = mount();
    expect(el.querySelector(".new-chat-intro")).toBeTruthy();
  });

  it("shows one persistent fork control after the final assistant message in each completed turn", () => {
    items = [
      projectionItem({ id: "u1", render_class: "user_chat", body: "first", timeline_seq: 1 }),
      projectionItem({ id: "a1", body: "working", timeline_seq: 2 }),
      projectionItem({ id: "a2", body: "first done", timeline_seq: 3 }),
      projectionItem({ id: "u2", render_class: "user_chat", body: "second", timeline_seq: 4 }),
      projectionItem({ id: "a3", body: "second done", timeline_seq: 5 }),
    ];

    const turns = [...mount().querySelectorAll(".chat-agent-turn")];
    expect(turns.map((turn) => turn.querySelector("button[aria-label='Fork turn']") != null)).toEqual([
      false,
      true,
      true,
    ]);
    expect(
      turns
        .filter((turn) => turn.querySelector("button[aria-label='Fork turn']"))
        .map((turn) => turn.querySelector(".chat-agent-text")?.textContent?.trim()),
    ).toEqual(["first done", "second done"]);
  });

  it("withholds the current turn fork control until generation finishes", () => {
    setSession({ runtime_state: "running", ready: false });
    items = [
      projectionItem({ id: "u1", render_class: "user_chat", body: "first", timeline_seq: 1 }),
      projectionItem({ id: "a1", body: "first done", timeline_seq: 2 }),
      projectionItem({ id: "u2", render_class: "user_chat", body: "second", timeline_seq: 3 }),
      projectionItem({ id: "a2", body: "still working", timeline_seq: 4 }),
    ];

    const turns = [...mount().querySelectorAll(".chat-agent-turn")];
    expect(turns.map((turn) => turn.querySelector("button[aria-label='Fork turn']") != null)).toEqual([
      true,
      false,
    ]);
  });

  it("updates fork controls when the fetched window starts inside a user turn", () => {
    items = [
      projectionItem({ id: "a1", body: "first done", timeline_seq: 2 }),
      projectionItem({ id: "u2", render_class: "user_chat", body: "second", timeline_seq: 3 }),
      projectionItem({ id: "a2", body: "second done", timeline_seq: 4 }),
    ];
    const el = mount();
    const forkable = () => [...el.querySelectorAll(".chat-agent-turn")].map(
      (turn) => turn.querySelector("button[aria-label='Fork turn']") != null,
    );

    expect(forkable()).toEqual([false, true]);
    setProjectionLeadingUserTurn(true);
    expect(forkable()).toEqual([true, true]);
    setProjectionLeadingUserTurn(false);
    expect(forkable()).toEqual([false, true]);
  });

  it("mounts a viewport of rows and a spacer for the rest, with nothing withheld", () => {
    // Every fetched row is reachable by scrolling, so the reveal control is
    // not what stands between the reader and these rows — only the DOM is
    // windowed, and the spacer holds the scroll height the rest would occupy.
    items = Array.from({ length: 400 }, (_, i) =>
      projectionItem({ id: `m${i}`, body: `message ${i}` }),
    );
    setProjectionTotal(400);

    const el = mount();
    const rows = () => [...el.querySelectorAll(".chat-agent-text")].map((r) => r.textContent!.trim());

    expect(rows().length).toBeGreaterThan(0);
    expect(rows().length).toBeLessThan(150);
    // The window holds the end of the thread, which is what the reader is on.
    expect(rows().at(-1)).toBe("message 399");

    const spacer = el.querySelector<HTMLElement>("[data-virtual-top]");
    expect(spacer).toBeTruthy();
    expect(parseFloat(spacer!.style.height)).toBeGreaterThan(0);
    expect(el.querySelector(".chat-timeline-reveal-older")).toBeNull();
  });

  it("does not replay the arrival animation for rows that were already there", () => {
    items = Array.from({ length: 5 }, (_, i) => projectionItem({ id: `m${i}`, body: `message ${i}` }));
    const el = mount();
    const turns = [...el.querySelectorAll(".chat-agent-turn")];
    expect(turns).toHaveLength(5);
    expect(turns.every((t) => t.hasAttribute("data-row-settled"))).toBe(true);
  });

  it("mounts a short thread whole, with no reveal control", () => {
    items = Array.from({ length: 20 }, (_, i) =>
      projectionItem({ id: `m${i}`, body: `message ${i}` }),
    );
    const el = mount();
    expect(el.querySelectorAll(".chat-agent-text")).toHaveLength(20);
    expect(el.querySelector(".chat-timeline-reveal-older")).toBeNull();
    expect(el.querySelector("[data-virtual-top]")).toBeNull();
  });

  it("nests a subagent's rows inside its Agent card, open from the start", () => {
    setSession({ runtime_state: "running", ready: false });
    items = [
      projectionItem({
        id: "agent",
        render_class: "tool_card",
        title: "Agent Audit the renderer",
        body: "",
        status: "running",
        stream_state: "streaming",
      }),
      projectionItem({
        id: "child-call",
        render_class: "command_card",
        title: "Bash rg render_class",
        body: "chatFormat.ts:9",
        parent_id: "agent",
      }),
      projectionItem({
        id: "child-text",
        render_class: "nested_transcript_card",
        title: "Subagent",
        body: "The allowlist lives in chatFormat.ts.",
        parent_id: "agent",
      }),
      projectionItem({ id: "answer", body: "Main agent answer" }),
    ];

    const el = mount();
    const scroll = el.querySelector(".chat-messages")!;
    // One card and one answer at the top level; the subagent's report is not
    // the main agent talking.
    expect(scroll.querySelectorAll(":scope > .chat-inline-event")).toHaveLength(1);
    expect(el.querySelectorAll(".chat-agent-text")).toHaveLength(1);

    // The subagent's work is the point of the card, so it is already showing.
    const nested = el.querySelector(".chat-inline-event-nested")!;
    expect(nested.textContent).toContain("rg render_class");
    expect(nested.querySelector(".chat-nested-text")?.textContent).toContain(
      "The allowlist lives in chatFormat.ts.",
    );

    // Closing it puts the running card's latest step back in the header.
    el.querySelector<HTMLButtonElement>(".chat-inline-event-expander")!.click();
    expect(el.querySelector(".chat-inline-event-nested")).toBeNull();
    expect(el.textContent).not.toContain("The allowlist lives");
    expect(el.querySelector(".chat-inline-event-latest")?.textContent).toContain("rg render_class");
  });

  // A backgrounded delegation: claude finishes the Agent call the moment the
  // agent is launched, then streams the agent's work under that finished card
  // while a separate task card tracks it. The work still has to read as the
  // subagent's, under the card that delegated.
  it("shows a backgrounded subagent's work under its finished Agent card", () => {
    items = [
      projectionItem({
        id: "agent",
        render_class: "tool_card",
        title: "Agent two step",
        body: "Working in the background.",
      }),
      projectionItem({
        id: "task",
        render_class: "background_card",
        title: "two step",
        body: "`notes.md` has 2 lines.",
        status: "running",
      }),
      projectionItem({
        id: "child-ls",
        render_class: "command_card",
        title: "Bash ls",
        body: "notes.md\none.txt",
        parent_id: "agent",
      }),
      projectionItem({
        id: "child-text",
        render_class: "nested_transcript_card",
        title: "Subagent",
        body: "The directory holds two files.",
        parent_id: "agent",
      }),
    ];

    const el = mount();
    const scroll = el.querySelector(".chat-messages")!;
    // The Agent card and the task card, each at the top level.
    expect(scroll.querySelectorAll(":scope > .chat-inline-event")).toHaveLength(2);

    // The delegation opens on its own work, and the launch line is all the
    // card itself has to say.
    const nested = el.querySelector(".chat-inline-event-nested")!;
    // "Read ls", not "Bash ls": the tool names itself once and the verb says
    // what the command did.
    expect(nested.textContent).toContain("ls");
    expect(nested.querySelector(".chat-nested-text")?.textContent).toContain(
      "The directory holds two files.",
    );
    expect(el.textContent).toContain("Working in the background.");
    expect(el.textContent).not.toContain("agentId");
  });

  it("shows the subagent's action count in the collapsed Agent card header", () => {
    items = [
      projectionItem({ id: "agent", render_class: "tool_card", title: "Agent Audit the renderer", body: "" }),
      // The prompt the subagent was handed is not one of its actions.
      projectionItem({
        id: "prompt",
        render_class: "subagent_card",
        title: "Asked subagent",
        body: "Audit the renderer.",
        parent_id: "agent",
      }),
      ...Array.from({ length: 12 }, (_, i) =>
        projectionItem({
          id: `call-${i}`,
          render_class: "command_card",
          title: `Bash rg pattern${i}`,
          body: "",
          parent_id: "agent",
        }),
      ),
      // The subagent's narration is not an action.
      projectionItem({
        id: "report",
        render_class: "nested_transcript_card",
        title: "Subagent",
        body: "Done.",
        parent_id: "agent",
      }),
    ];
    const el = mount();
    const header = el.querySelector(".chat-inline-event-header")!;
    expect(header.querySelector(".chat-inline-event-count")?.textContent).toBe("12 actions");
    // Finished, so it neither spins nor shows a latest-action line.
    expect(el.querySelector(".chat-inline-event-running")).toBeNull();
    expect(header.querySelector(".chat-inline-event-latest")).toBeNull();
  });

  it("caps an open Agent card with 100+ actions and reveals older ones on demand", () => {
    items = [
      projectionItem({ id: "agent", render_class: "tool_card", title: "Agent Sweep the repo", body: "" }),
      ...Array.from({ length: 120 }, (_, i) =>
        projectionItem({
          id: `call-${i}`,
          render_class: "command_card",
          title: `Bash rg step${i}`,
          body: "",
          parent_id: "agent",
        }),
      ),
    ];
    const el = mount();
    expect(el.querySelector(".chat-inline-event-count")?.textContent).toBe("120 actions");
    el.querySelector<HTMLButtonElement>(".chat-inline-event-expander")!.click();

    const nested = el.querySelector(".chat-inline-event-nested")!;
    const rows = () => [...nested.querySelectorAll(":scope > .chat-inline-event")].map((r) => r.textContent!);
    expect(rows()).toHaveLength(50);
    // The newest actions stay mounted: a running subagent's work arrives there.
    expect(rows().at(-1)).toContain("step119");
    expect(rows()[0]).toContain("step70");

    const reveal = nested.querySelector<HTMLButtonElement>(":scope > .chat-inline-event-reveal-older");
    expect(reveal?.textContent).toContain("70");
    reveal!.click();
    expect(rows()).toHaveLength(100);
    nested.querySelector<HTMLButtonElement>(":scope > .chat-inline-event-reveal-older")!.click();
    expect(rows()).toHaveLength(120);
    expect(nested.querySelector(".chat-inline-event-reveal-older")).toBeNull();
  });

  it("follows a running subagent's new action into an open, capped card", () => {
    setSession({ runtime_state: "running", ready: false });
    const call = (i: number) =>
      projectionItem({
        id: `call-${i}`,
        render_class: "command_card",
        title: `Bash rg step${i}`,
        body: "",
        parent_id: "agent",
      });
    const agent = projectionItem({
      id: "agent",
      render_class: "tool_card",
      title: "Agent Sweep the repo",
      body: "",
      status: "running",
      stream_state: "streaming",
    });
    const before = [agent, ...Array.from({ length: 110 }, (_, i) => call(i))];
    setLiveItems(before);
    const el = mount();
    const header = el.querySelector(".chat-inline-event-header")!;
    expect(header.querySelector(".chat-inline-event-latest")?.textContent).toContain("step109");
    expect(header.querySelector(".chat-inline-event-count")?.textContent).toBe("110 actions");

    el.querySelector<HTMLButtonElement>(".chat-inline-event-expander")!.click();
    const nested = el.querySelector(".chat-inline-event-nested")!;
    const rows = () => [...nested.querySelectorAll(":scope > .chat-inline-event")].map((r) => r.textContent!);
    const reveal = () => nested.querySelector(":scope > .chat-inline-event-reveal-older")?.textContent;
    expect(rows()).toHaveLength(50);
    expect(rows().at(-1)).toContain("step109");
    expect(reveal()).toContain("60");

    // The subagent takes another action while the card is open and capped.
    setLiveItems([...before, call(110)]);

    // Same card, still open: the window slides to the new action rather than
    // growing past the cap or holding the old rows.
    expect(el.querySelector(".chat-inline-event-nested")).toBe(nested);
    expect(rows()).toHaveLength(50);
    expect(rows().at(-1)).toContain("step110");
    expect(rows()[0]).toContain("step61");
    expect(reveal()).toContain("61");
    expect(header.querySelector(".chat-inline-event-count")?.textContent).toBe("111 actions");
  });

  it("keeps a background task running after the turn goes idle", () => {
    items = [
      projectionItem({
        id: "bg",
        render_class: "background_card",
        title: "Run the test suite",
        body: "",
        status: "running",
        stream_state: "streaming",
      }),
    ];
    const card = mount().querySelector(".chat-inline-event")!;
    expect(card.classList.contains("chat-inline-event-running")).toBe(true);
    expect(card.textContent).toContain("Background");
    expect(card.querySelector(".chat-inline-event-spinner")).not.toBeNull();
  });

  // The card #270 folds a backgrounded subagent into: the Agent tool card, not
  // a background card. The main turn has ended, so only the agent mark keeps
  // it live; then the task ends and its report lands on the same card.
  it("keeps a folded background subagent's Agent card live after the turn, then shows its output", () => {
    const agent = projectionItem({
      id: "agent",
      render_class: "tool_card",
      title: "Agent two step",
      body: "Working in the background.",
      status: "running",
      stream_state: "streaming",
      background_agent: true,
    });
    const call = projectionItem({
      id: "call",
      render_class: "command_card",
      title: "Bash rg render_class",
      body: "",
      parent_id: "agent",
    });
    setLiveItems([agent, call]);
    const el = mount();
    const toggle = () => el.querySelector<HTMLButtonElement>(".chat-inline-event-expander")!.click();
    // Collapsed is where the header carries the latest action.
    if (el.querySelector(".chat-inline-event-nested")) toggle();
    const card = el.querySelector(".chat-inline-event")!;
    expect(card.classList.contains("chat-inline-event-running")).toBe(true);
    expect(card.querySelector(".chat-inline-event-spinner")).not.toBeNull();
    expect(card.querySelector(".chat-inline-event-latest")?.textContent).toContain("rg render_class");

    setLiveItems([
      {
        ...agent,
        status: "complete",
        stream_state: "complete",
        body: "`one.txt` has 2 lines.\nOutput: /tmp/claude/sess/tasks/aea5a10fd8ec72dec.output",
      },
      call,
    ]);
    const done = el.querySelector(".chat-inline-event")!;
    expect(done.classList.contains("chat-inline-event-running")).toBe(false);
    expect(done.querySelector(".chat-inline-event-spinner")).toBeNull();
    if (!el.querySelector(".chat-inline-event-nested")) toggle();
    expect(el.textContent).toContain("Output: /tmp/claude/sess/tasks/aea5a10fd8ec72dec.output");
  });

  it("marks a running command without attaching the looping loader", () => {
    setSession({ runtime_state: "running", ready: false });
    items = [
      projectionItem({
        id: "cmd",
        render_class: "command_card",
        title: "Ran cargo test",
        body: "",
        status: "running",
      }),
    ];

    const command = mount().querySelector(".chat-inline-event");
    expect(command?.classList.contains("chat-inline-event-running")).toBe(true);
    expect(command?.classList.contains("chat-inline-event-loading")).toBe(false);
    // The visible signal, not just the class: a tint alone left a running
    // command looking the same as a finished one.
    expect(command?.querySelector(".chat-inline-event-spinner")).not.toBeNull();
  });

  // An interrupted or crashed turn leaves its cards marked "running" forever,
  // so the spinner has to come off the card that is already on screen. Asserted
  // across the transition, without remounting: a card that read the state once
  // at mount would pass a static check and still spin for the rest of the
  // session in the real app.
  it("stops spinning a card on screen once the agent goes idle", () => {
    setSession({ runtime_state: "running", ready: false });
    items = [
      projectionItem({
        id: "cmd",
        render_class: "command_card",
        title: "Ran cargo test",
        body: "",
        status: "running",
      }),
    ];

    const el = mount();
    const command = el.querySelector(".chat-inline-event")!;
    expect(command.querySelector(".chat-inline-event-spinner")).not.toBeNull();

    setSession({ runtime_state: "ready", ready: true });

    // Same node, not a re-render of a fresh one.
    expect(el.querySelector(".chat-inline-event")).toBe(command);
    expect(command.querySelector(".chat-inline-event-spinner")).toBeNull();
    expect(command.classList.contains("chat-inline-event-running")).toBe(false);
  });

  it("leaves a finished command without a spinner", () => {
    setSession({ runtime_state: "running", ready: false });
    items = [
      projectionItem({
        id: "cmd",
        render_class: "command_card",
        title: "Ran cargo test",
        body: "",
        status: "complete",
      }),
    ];

    expect(mount().querySelector(".chat-inline-event-spinner")).toBeNull();
  });

  describe("a card that delegated to a subagent", () => {
    // The whole point of these rows: a subagent's reads and writes are the
    // work, and before this they sat behind a "+" that looked exactly like
    // every other tool call's.
    function delegationItems() {
      return [
        projectionItem({
          id: "agent",
          render_class: "tool_card",
          title: "Agent Count .rs files",
          body: "<tools-used-before-summary>Bash</tools-used-before-summary>\n\nFound one file.",
          status: "complete",
        }),
        projectionItem({
          id: "ask",
          parent_id: "agent",
          render_class: "subagent_card",
          title: "Asked subagent",
          body: "Count the .rs files.",
          status: "complete",
        }),
        projectionItem({
          id: "ran",
          parent_id: "agent",
          render_class: "command_card",
          title: "Ran cargo test --lib",
          body: "1",
          status: "complete",
        }),
      ];
    }

    it("shows what the subagent ran without anyone clicking", () => {
      items = delegationItems();
      const nested = mount().querySelector(".chat-inline-event-nested");
      expect(nested).not.toBeNull();
      expect(nested!.textContent).toContain("cargo test --lib");
    });

    it("reads as a subagent rather than as one more tool use", () => {
      items = delegationItems();
      const card = mount().querySelector(".chat-inline-event-delegation");
      expect(card).not.toBeNull();
      expect(card!.querySelector(".chat-inline-event-action")?.textContent).toBe("Subagent");
      expect(card!.querySelector(".chat-inline-event-chip-label")?.textContent).toBe("Count .rs files");
    });

    it("can still be collapsed, and an ordinary tool card stays shut", () => {
      items = delegationItems();
      const el = mount();
      (el.querySelector(".chat-inline-event-delegation .chat-inline-event-expander") as HTMLButtonElement).click();
      expect(el.querySelector(".chat-inline-event-nested")).toBeNull();

      dispose?.();
      host?.remove();
      items = [
        projectionItem({ id: "t", render_class: "tool_card", title: "ToolSearch select:Read", body: "Loaded Read" }),
      ];
      expect(mount().querySelector(".chat-inline-event-body")).toBeNull();
    });
  });
});

describe("Timeline window against the daemon's", () => {
  it("does not offer earlier messages for fetched rows hidden by display filtering", () => {
    items = [
      projectionItem({ id: "visible" }),
      projectionItem({ id: "status", render_class: "status_card" }),
      projectionItem({ id: "streaming", stream_state: "streaming" }),
    ];
    setProjectionTotal(3);

    const el = mount();
    expect(el.querySelector(".chat-timeline-reveal-older")).toBeNull();
    expect(expandThreadProjection).not.toHaveBeenCalled();
  });

  it("counts fetched nested rows and filtered parents in the daemon's units", () => {
    items = [
      projectionItem({ id: "parent", render_class: "status_card" }),
      projectionItem({ id: "child", parent_id: "parent" }),
      projectionItem({ id: "child-2", parent_id: "parent" }),
      projectionItem({ id: "visible" }),
    ];
    setProjectionTotal(4);

    const el = mount();
    const reveal = el.querySelector<HTMLButtonElement>(".chat-timeline-reveal-older");
    expect(reveal?.textContent).toContain("(2)");
    reveal!.click();
    expect(expandThreadProjection).toHaveBeenCalledWith(1);
  });

  it("does not count locally pending rows as fetched projection rows", () => {
    const fetched = projectionItem({ id: "fetched" });
    items = [fetched, projectionItem({ id: "pending", render_class: "user_chat" })];
    setRawProjection([fetched]);
    setProjectionTotal(3);

    const el = mount();
    expect(el.querySelector(".chat-timeline-reveal-older")?.textContent).toContain("(2)");
  });

  it("counts rows the daemon holds but this pull did not fetch", () => {
    // 150 fetched out of 4000: the reveal control speaks for the whole thread,
    // not just the part of it that reached the renderer.
    items = Array.from({ length: 150 }, (_, i) =>
      projectionItem({ id: `m${i}`, body: `message ${i}` }),
    );
    setProjectionTotal(4000);

    const el = mount();
    const reveal = el.querySelector<HTMLButtonElement>(".chat-timeline-reveal-older");
    expect(reveal?.textContent).toContain("3850");
  });

  it("asks the daemon for more once the mounted window has caught up", () => {
    items = Array.from({ length: 150 }, (_, i) =>
      projectionItem({ id: `m${i}`, body: `message ${i}` }),
    );
    setProjectionTotal(4000);

    const el = mount();
    el.querySelector<HTMLButtonElement>(".chat-timeline-reveal-older")!.click();
    expect(expandThreadProjection).toHaveBeenCalledWith(1);
  });

  it("offers no reveal control while every fetched row is scrollable", () => {
    // 400 fetched of 400: the rows outside the mounted window are reachable by
    // scrolling, so there is nothing to reveal and nothing to ask the daemon.
    items = Array.from({ length: 400 }, (_, i) =>
      projectionItem({ id: `m${i}`, body: `message ${i}` }),
    );
    setProjectionTotal(400);

    const el = mount();
    expect(el.querySelector(".chat-timeline-reveal-older")).toBeNull();
    expect(expandThreadProjection).not.toHaveBeenCalled();
  });

  it("drops the reveal control when the daemon holds nothing older", () => {
    items = Array.from({ length: 20 }, (_, i) =>
      projectionItem({ id: `m${i}`, body: `message ${i}` }),
    );
    setProjectionTotal(20);

    const el = mount();
    expect(el.querySelector(".chat-timeline-reveal-older")).toBeNull();
  });

describe("find in chat", () => {
  function find(el: HTMLElement) {
    return el.querySelector<HTMLInputElement>(".chat-find-input")!;
  }
  function type(el: HTMLElement, text: string) {
    const input = find(el);
    input.value = text;
    input.dispatchEvent(new Event("input", { bubbles: true }));
  }
  const count = (el: HTMLElement) => el.querySelector(".chat-find-count")?.textContent;

  it("opens on request and closes on Escape", () => {
    items = [projectionItem({ id: "a", body: "hello" })];
    const el = mount();
    expect(el.querySelector(".chat-find")).toBeNull();

    chatFindStore.request();
    expect(el.querySelector(".chat-find")).toBeTruthy();

    find(el).dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    expect(el.querySelector(".chat-find")).toBeNull();
  });

  it("finds a row that is nowhere near the mounted window and mounts it", () => {
    // The needle is the third row of four hundred: with the column virtualized
    // it has no DOM at all until the search places it.
    items = Array.from({ length: 400 }, (_, i) =>
      projectionItem({ id: `m${i}`, body: i === 2 ? "the needle is here" : `filler ${i}` }),
    );
    setProjectionTotal(400);
    const el = mount();
    expect(el.querySelector('[data-row-id="m2"]')).toBeNull();

    chatFindStore.request();
    type(el, "needle");

    expect(count(el)).toBe("1 of 1");
    expect(el.querySelector('[data-row-id="m2"]')).toBeTruthy();
  });

  it("steps through every match and wraps", () => {
    items = Array.from({ length: 50 }, (_, i) =>
      projectionItem({ id: `m${i}`, body: i % 10 === 0 ? "needle" : `filler ${i}` }),
    );
    setProjectionTotal(50);
    const el = mount();
    chatFindStore.request();
    type(el, "needle");
    expect(count(el)).toBe("1 of 5");

    const next = el.querySelectorAll<HTMLButtonElement>(".chat-find-step")[1];
    next.click();
    expect(count(el)).toBe("2 of 5");
    for (let i = 0; i < 4; i++) next.click();
    expect(count(el)).toBe("1 of 5");

    el.querySelectorAll<HTMLButtonElement>(".chat-find-step")[0].click();
    expect(count(el)).toBe("5 of 5");
  });

  it("marks the row the current match is in", () => {
    items = [
      projectionItem({ id: "a", body: "nothing here" }),
      projectionItem({ id: "b", body: "the needle" }),
    ];
    setProjectionTotal(2);
    const el = mount();
    chatFindStore.request();
    type(el, "needle");

    return Promise.resolve().then(() => {
      expect(el.querySelector(".chat-row-find-active")?.getAttribute("data-row-id")).toBe("b");
    });
  });

  it("pulls older history in while a search runs, and stops when it is all here", () => {
    items = Array.from({ length: 150 }, (_, i) => projectionItem({ id: `m${i}`, body: `filler ${i}` }));
    setProjectionTotal(4000);
    const el = mount();
    chatFindStore.request();
    type(el, "needle");

    expect(expandThreadProjection).toHaveBeenCalledWith(1);
    expandThreadProjection.mockClear();

    // The next page lands: ask again, because the daemon still holds more.
    setLiveItems(
      Array.from({ length: 300 }, (_, i) => projectionItem({ id: `m${i}`, body: `filler ${i}` })),
    );
    expect(expandThreadProjection).toHaveBeenCalledWith(1);
    expandThreadProjection.mockClear();

    // Everything the daemon holds is here: nothing more to ask for.
    setProjectionTotal(300);
    setLiveItems(
      Array.from({ length: 300 }, (_, i) => projectionItem({ id: `m${i}`, body: `filler ${i}x` })),
    );
    expect(expandThreadProjection).not.toHaveBeenCalled();
  });

  it("leaves the daemon alone while the field is empty", () => {
    items = Array.from({ length: 150 }, (_, i) => projectionItem({ id: `m${i}`, body: `filler ${i}` }));
    setProjectionTotal(4000);
    const el = mount();
    chatFindStore.request();
    type(el, "   ");

    expect(expandThreadProjection).not.toHaveBeenCalled();
  });

  it("searches rows nested inside an agent card, and places the card", () => {
    items = [
      projectionItem({ id: "agent", render_class: "tool_card", title: "Agent", body: "ran a subagent" }),
      projectionItem({ id: "child", parent_id: "agent", body: "the needle, deep inside" }),
      projectionItem({ id: "after", body: "later message" }),
    ];
    setProjectionTotal(2);
    const el = mount();
    chatFindStore.request();
    type(el, "needle");

    expect(count(el)).toBe("1 of 1");
    return Promise.resolve().then(() => {
      expect(el.querySelector(".chat-row-find-active")?.getAttribute("data-row-id")).toBe("agent");
    });
  });
});


// The regressions #309 shipped: the sticky-bottom logic ran on the reader's
// own scrolls, and every projection refresh re-placed the view from estimated
// row heights. Together they made a chat impossible to scroll — a small scroll
// up was undone, and a refresh threw the view somewhere else entirely.
describe("scrolling by hand", () => {
  async function mountScrolled(rows = 60) {
    stubResizeObserver();
    items = Array.from({ length: rows }, (_, i) =>
      projectionItem({ id: `m${i}`, body: `message ${i}` }),
    );
    setProjectionTotal(rows);
    const el = mount().querySelector<HTMLElement>(".chat-timeline-scroll")!;
    await new Promise((resolve) => requestAnimationFrame(resolve));
    // An instant scroll lands synchronously, as it does in a browser.
    const scrollTo = vi.fn((opts: ScrollToOptions) => {
      el.scrollTop = opts.top ?? el.scrollTop;
    });
    el.scrollTo = scrollTo as unknown as typeof el.scrollTo;
    return { el, scrollTo };
  }

  const frame = () => new Promise((resolve) => requestAnimationFrame(resolve));

  it("keeps a small scroll up, inside the stick-to-bottom zone", async () => {
    // A trackpad delivers tens of pixels at a time — less than the 80px zone
    // that counts as "at the bottom". Pinning on the reader's own scroll meant
    // every one of those was undone, so the chat could not be scrolled at all.
    const { el, scrollTo } = await mountScrolled();
    setScrollMetrics(el, { scrollTop: 2000, clientHeight: 300, scrollHeight: 2300 });
    el.dispatchEvent(new Event("scroll"));
    await frame();
    scrollTo.mockClear();

    setScrollMetrics(el, { scrollTop: 1965, clientHeight: 300, scrollHeight: 2300 });
    el.dispatchEvent(new Event("scroll"));
    await frame();

    expect(scrollTo).not.toHaveBeenCalled();
    expect(el.scrollTop).toBe(1965);
  });

  it("leaves a run of small wheel steps alone, unsnapped", async () => {
    // What a trackpad produces: many small deltas in a row. Every one of them
    // must land exactly where the browser put it — no pin, no re-anchor, no
    // alignment to a row boundary, which is what reads as snapping from
    // message to message.
    const { el, scrollTo } = await mountScrolled();
    // Start clear of the stick-to-bottom zone, the way a reader who has
    // already nudged the view up is.
    setScrollMetrics(el, { scrollTop: 2150, clientHeight: 300, scrollHeight: 2600 });
    el.dispatchEvent(new Event("scroll"));
    await frame();
    scrollTo.mockClear();
    const positions = [2115, 2080, 2045, 2010, 1975, 1940];
    const landed: number[] = [];
    for (const scrollTop of positions) {
      setScrollMetrics(el, { scrollTop, clientHeight: 300, scrollHeight: 2600 });
      el.dispatchEvent(new Event("scroll"));
      await frame();
      landed.push(el.scrollTop);
    }

    expect(landed).toEqual(positions);
    expect(scrollTo).not.toHaveBeenCalled();
  });

  it("writes no scroll when a row is measured under a reader who scrolled up", async () => {
    // Rows are estimated until they have been on screen, so measuring one
    // changes the spacers around it. Correcting for that with a scroll write
    // is the snap; the browser's own scroll anchoring handles it without one.
    const observed = stubResizeObserver();
    items = Array.from({ length: 60 }, (_, i) =>
      projectionItem({ id: `m${i}`, body: `message ${i}` }),
    );
    setProjectionTotal(60);
    const el = mount().querySelector<HTMLElement>(".chat-timeline-scroll")!;
    await new Promise((resolve) => requestAnimationFrame(resolve));
    const scrollTo = vi.fn();
    el.scrollTo = scrollTo as unknown as typeof el.scrollTo;
    setScrollMetrics(el, { scrollTop: 800, clientHeight: 300, scrollHeight: 2600 });
    el.dispatchEvent(new Event("scroll"));
    await frame();
    scrollTo.mockClear();

    // The row observer is the second one this component makes; report a row
    // that turned out far taller than its estimate.
    const row = el.querySelector<HTMLElement>("[data-row-id]")!;
    (observed[1].callback as unknown as (entries: unknown[]) => void)([
      { target: row, borderBoxSize: [{ blockSize: 400 }] },
    ]);
    await frame();

    expect(scrollTo).not.toHaveBeenCalled();
    expect(el.scrollTop).toBe(800);
  });

  it("keeps a drag of the scrollbar to the top", async () => {
    const { el, scrollTo } = await mountScrolled();
    setScrollMetrics(el, { scrollTop: 0, clientHeight: 300, scrollHeight: 2300 });
    el.dispatchEvent(new Event("scroll"));
    await frame();

    expect(scrollTo).not.toHaveBeenCalled();
    expect(el.scrollTop).toBe(0);
  });

  it("does not re-place the view when a refresh only adds rows below", async () => {
    // Re-anchoring costs a scroll write worked out from row heights that are
    // still estimates for rows never mounted, which is what threw the reader
    // towards the top of the thread on every tick of a live chat.
    const { el, scrollTo } = await mountScrolled();
    setScrollMetrics(el, { scrollTop: 900, clientHeight: 300, scrollHeight: 2300 });
    el.dispatchEvent(new Event("scroll"));
    await frame();
    scrollTo.mockClear();

    setLiveItems([
      ...items,
      projectionItem({ id: "new", body: "a reply that just arrived" }),
    ]);
    await frame();
    await Promise.resolve();

    expect(scrollTo).not.toHaveBeenCalled();
    expect(el.scrollTop).toBe(900);
  });

  it("keeps a scroll downwards where the reader put it", async () => {
    // The other half of the report: scrolling down threw the chat to the top.
    // A refresh re-placed the view from offsets that are estimates for rows
    // never mounted, and those estimates fall short of a thread full of code
    // blocks, so the write landed far above where the reader was.
    const { el, scrollTo } = await mountScrolled();
    setScrollMetrics(el, { scrollTop: 600, clientHeight: 300, scrollHeight: 2300 });
    el.dispatchEvent(new Event("scroll"));
    await frame();
    setScrollMetrics(el, { scrollTop: 740, clientHeight: 300, scrollHeight: 2300 });
    el.dispatchEvent(new Event("scroll"));
    await frame();
    scrollTo.mockClear();

    setLiveItems([...items, projectionItem({ id: "new", body: "a reply" })]);
    await frame();
    await Promise.resolve();

    expect(scrollTo).not.toHaveBeenCalled();
    expect(el.scrollTop).toBe(740);
  });

  it("keeps the same message anchored when older history lands above them", async () => {
    // "Show earlier messages", and the pages a search pulls in: rows arrive
    // *above* the reader and push everything down. The view has to move down
    // with them by exactly that much — and never to the top of the thread,
    // which is what an absolute scroll worked out from estimated heights did.
    const { el, scrollTo } = await mountScrolled();
    setScrollMetrics(el, { scrollTop: 900, clientHeight: 300, scrollHeight: 2300 });
    el.dispatchEvent(new Event("scroll"));
    await frame();
    scrollTo.mockClear();
    const was = el.scrollTop;

    const older = Array.from({ length: 12 }, (_, i) =>
      projectionItem({ id: `older${i}`, render_class: "user_chat", body: `earlier message ${i}` }),
    );
    setLiveItems([...older, ...items]);
    await frame();
    await Promise.resolve();

    // Everything above the reader grew by exactly the height of the rows that
    // arrived, so the view moves down by exactly that much: the message they
    // were reading stays under the same pixel. Anything else — and in
    // particular 0 — means it did not.
    const added = older.reduce((sum, row) => sum + estimateRowHeight(row), 0);
    expect(added).toBeGreaterThan(0);
    expect(el.scrollTop).toBe(was + added);
    expect(el.scrollTop).not.toBe(0);
    // Written instantly: the scroller is smooth, and an animated correction
    // can be cut short by the next one.
    expect(scrollTo).toHaveBeenCalledWith({ top: was + added, behavior: "instant" });
  });

  it("does not walk towards the top as rows above are measured", async () => {
    // The loop behind "scrolling up snaps to the top": a row above the
    // viewport turns out taller than its estimate, everything below it moves
    // down, and the reader goes with it — which mounts more rows above, which
    // measure taller, and so on until the thread is at the top.
    const observed = stubResizeObserver();
    // Row 0 is the only row of its kind. A measurement also rescales the
    // estimates of unmeasured rows of the same kind, and that is not what is
    // under test here: this way the only thing that changes above the reader
    // is row 0 itself.
    items = Array.from({ length: 60 }, (_, i) =>
      projectionItem({
        id: `m${i}`,
        render_class: i === 0 ? "user_chat" : "assistant_chat",
        body: `message ${i}`,
      }),
    );
    setProjectionTotal(60);
    // Row heights are cached per thread for the life of the module, and the
    // tests above measured rows on thread 1. A thread of its own starts this
    // one from the estimates.
    const el = mount(323).querySelector<HTMLElement>(".chat-timeline-scroll")!;
    await new Promise((resolve) => requestAnimationFrame(resolve));
    // An instant scroll lands synchronously, as it does in a browser.
    const scrollTo = vi.fn((opts: ScrollToOptions) => {
      el.scrollTop = opts.top ?? el.scrollTop;
    });
    el.scrollTo = scrollTo as unknown as typeof el.scrollTo;

    // jsdom lays nothing out, so place the start of the content where a
    // browser would: `scrollTop` above the scroller's top edge. That is where
    // both the spacer standing in for unmounted rows and row 0 begin. Without
    // this every rect is zero, the view reads as starting in row 0 — which has
    // nothing above it to grow — and no correction is ever needed.
    const rect = vi
      .spyOn(Element.prototype, "getBoundingClientRect")
      .mockImplementation(function (this: Element) {
        const atStart = this.matches("[data-virtual-top], [data-row-id='m0']");
        return new DOMRect(0, atStart ? -el.scrollTop : 0, 0, 0);
      });
    onTestFinished(() => rect.mockRestore());

    setScrollMetrics(el, { scrollTop: 900, clientHeight: 300, scrollHeight: 2300 });
    el.dispatchEvent(new Event("scroll"));
    await frame();
    scrollTo.mockClear();
    const was = el.scrollTop;
    // The window now starts at row 0, and the reader is well down the thread
    // with all of row 0 above them.
    const row = el.querySelector<HTMLElement>("[data-row-id]")!;
    expect(row.dataset.rowId).toBe("m0");
    // The reader is well down the thread: row 0 is entirely above them.
    const estimate = estimateRowHeight(items[0]);
    expect(was).toBeGreaterThan(estimate * 5);

    // Row 0 measures far taller than its estimate.
    (observed[1].callback as unknown as (entries: unknown[]) => void)([
      { target: row, borderBoxSize: [{ blockSize: 300 }] },
    ]);
    await frame();

    // Everything below row 0 moved down by exactly the growth, so the view
    // moves down by exactly that much — instantly, as a difference — and the
    // content under the reader does not move.
    const expected = was + (300 - estimate);
    expect(el.scrollTop).toBe(expected);
    expect(el.scrollTop).not.toBe(0);
    expect(scrollTo).toHaveBeenCalledWith({ top: expected, behavior: "instant" });
  });

  /**
   * Mounts a thread whose row m20 holds three paragraphs, lays it out as a
   * browser would, and puts the reader `readAt` px into m20.
   *
   * Content coordinates: rows above m20 at their 60px estimates, so m20 starts
   * at 1200. The scroller's top edge is at 0, so a rect is its content
   * position less `scrollTop`. With `measureText`, ranges are measured too
   * (jsdom measures none): a paragraph's text sits where the paragraph does,
   * so the reader's line can land in a text node rather than an element.
   */
  async function mountReadingRow(threadId: number, readAt: number, measureText = false) {
    const observed = stubResizeObserver();
    items = Array.from({ length: 60 }, (_, i) =>
      projectionItem(
        i === 20
          ? { id: "m20", render_class: "assistant_chat", body: "first\n\nsecond\n\nthird" }
          : { id: `m${i}`, render_class: "user_chat", body: `message ${i}` },
      ),
    );
    setProjectionTotal(60);
    // A thread of its own, so no heights cached by another test leak in.
    const el = mount(threadId).querySelector<HTMLElement>(".chat-timeline-scroll")!;
    await new Promise((resolve) => requestAnimationFrame(resolve));
    const scrollTo = vi.fn((opts: ScrollToOptions) => {
      el.scrollTop = opts.top ?? el.scrollTop;
    });
    el.scrollTo = scrollTo as unknown as typeof el.scrollTo;

    const ROW_TOP = 20 * estimateRowHeight(items[0]);
    const paras = { first: 60, second: 60, third: 80 };
    const at = (top: number, height: number) => new DOMRect(0, top - el.scrollTop, 100, height);
    const rect = vi
      .spyOn(Element.prototype, "getBoundingClientRect")
      .mockImplementation(function (this: Element) {
        if (this.matches("[data-virtual-top], [data-row-id='m0']")) return at(0, 0);
        const row = el.querySelector("[data-row-id='m20']");
        if (!row || !row.contains(this)) return new DOMRect(0, 0, 0, 0);
        const [p1, p2, p3] = Array.from(row.querySelectorAll("p"));
        if (this === p1) return at(ROW_TOP, paras.first);
        if (this === p2) return at(ROW_TOP + paras.first, paras.second);
        if (this === p3) return at(ROW_TOP + paras.first + paras.second, paras.third);
        return at(ROW_TOP, paras.first + paras.second + paras.third);
      });
    onTestFinished(() => rect.mockRestore());
    if (measureText) {
      Range.prototype.getBoundingClientRect = function (this: Range) {
        const node = this.startContainer;
        const owner = node instanceof Element ? node : node.parentElement;
        return owner ? owner.getBoundingClientRect() : new DOMRect(0, 0, 0, 0);
      };
      onTestFinished(() => {
        delete (Range.prototype as { getBoundingClientRect?: unknown }).getBoundingClientRect;
      });
    }
    const grow = async () => {
      const row = el.querySelector<HTMLElement>("[data-row-id='m20']")!;
      (observed[1].callback as unknown as (entries: unknown[]) => void)([
        { target: row, borderBoxSize: [{ blockSize: paras.first + paras.second + paras.third }] },
      ]);
      await frame();
    };

    // Bring m20 into view and give it its real height, as mounting does in a
    // browser, before the reader settles in it: until then its offsets are
    // estimates, and a line past the estimate would read as the next row.
    setScrollMetrics(el, { scrollTop: ROW_TOP, clientHeight: 300, scrollHeight: 5000 });
    el.dispatchEvent(new Event("scroll"));
    await frame();
    expect(el.querySelectorAll("[data-row-id='m20'] p")).toHaveLength(3);
    await grow();
    expect(el.scrollTop).toBe(ROW_TOP);

    el.scrollTop = ROW_TOP + readAt;
    el.dispatchEvent(new Event("scroll"));
    await frame();
    scrollTo.mockClear();
    return { el, scrollTo, paras, grow, ROW_TOP };
  }

  it("keeps the reader's line still when content above it grows inside the same row", async () => {
    // Browser scroll anchoring is off on the scroller, so nothing else covers
    // this: an image loading in an earlier action of an expanded Agent card,
    // while the reader is further down the same card. The row's start does
    // not move, so the between-row correction comes out zero — what they were
    // reading still moves down, and has to be taken back out.
    //
    // The reader is 100px into m20, partway through its second paragraph.
    const { el, scrollTo, paras, grow, ROW_TOP } = await mountReadingRow(325, 100);

    // The first paragraph — above the reader, inside the same row — grows.
    // A frame can run before the row observer reports it (the reader is
    // scrolling); that must not take the grown layout as its starting point.
    paras.first += 120;
    el.dispatchEvent(new Event("scroll"));
    await frame();
    await grow();

    // The text under the reader moved down by exactly that, so the view does.
    expect(el.scrollTop).toBe(ROW_TOP + 100 + 120);
    expect(scrollTo).toHaveBeenCalledWith({ top: ROW_TOP + 100 + 120, behavior: "instant" });
    scrollTo.mockClear();

    // Growth below the reader's line moves nothing they can see: no correction.
    paras.third += 100;
    await grow();
    expect(el.scrollTop).toBe(ROW_TOP + 100 + 120);
    expect(scrollTo).not.toHaveBeenCalled();
  });

  it("keeps the reader's line still when they are in the last paragraph of the row", async () => {
    // The reader is 140px into m20, inside its third and last paragraph —
    // plain text, with nothing after it in the row to stand in for it. An
    // earlier paragraph growing still moves that text, and has to be taken
    // back out.
    const { el, scrollTo, paras, grow, ROW_TOP } = await mountReadingRow(326, 140, true);

    paras.first += 120;
    await grow();

    expect(el.scrollTop).toBe(ROW_TOP + 140 + 120);
    expect(scrollTo).toHaveBeenCalledWith({ top: ROW_TOP + 140 + 120, behavior: "instant" });
  });

  it("does not scroll when the paragraph the reader is in grows below their line", async () => {
    // The reader is 100px into m20, partway through its second paragraph, and
    // that paragraph grows at its end — command output arriving in the card
    // they are reading. The paragraph after it moves down, but nothing above
    // the reader's line did: the view must stay where it is.
    const { el, scrollTo, paras, grow, ROW_TOP } = await mountReadingRow(327, 100, true);

    paras.second += 100;
    await grow();

    expect(el.scrollTop).toBe(ROW_TOP + 100);
    expect(scrollTo).not.toHaveBeenCalled();
  });

  it("still follows a growing turn when the reader is at the bottom", async () => {
    const { el, scrollTo } = await mountScrolled();
    setScrollMetrics(el, { scrollTop: 2000, clientHeight: 300, scrollHeight: 2300 });
    el.dispatchEvent(new Event("scroll"));
    await frame();
    scrollTo.mockClear();

    setLiveItems([...items, projectionItem({ id: "new", body: "streaming reply" })]);
    await frame();
    await Promise.resolve();

    expect(scrollTo).toHaveBeenCalled();
  });

  it("re-sticks once the reader scrolls back down to the bottom", async () => {
    const { el, scrollTo } = await mountScrolled();
    setScrollMetrics(el, { scrollTop: 1200, clientHeight: 300, scrollHeight: 2300 });
    el.dispatchEvent(new Event("scroll"));
    await frame();
    setScrollMetrics(el, { scrollTop: 2000, clientHeight: 300, scrollHeight: 2300 });
    el.dispatchEvent(new Event("scroll"));
    await frame();
    scrollTo.mockClear();

    setLiveItems([...items, projectionItem({ id: "new", body: "streaming reply" })]);
    await frame();
    await Promise.resolve();

    expect(scrollTo).toHaveBeenCalled();
  });
});
});
