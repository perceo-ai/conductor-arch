// @vitest-environment node
import { describe, expect, it } from "vitest";
import {
  forkableTurnEndIds,
  isDisplayableTimelineItem,
  nestTimelineItems,
  showsNewChatIntro,
  showsRunning,
  timelineScrollSignature,
  timelineWindow,
  withoutPlanSource,
} from "./timeline";
import type { ArchcarProjectionItem } from "@/bridge/protocol";
import { activeSubagentCount } from "./chatBusy";

// Assistant text renders only when finalized; reasoning, command, and other
// activity cards render live so the agent's current state is visible.
function item(overrides: Partial<ArchcarProjectionItem>): ArchcarProjectionItem {
  return {
    id: "x",
    sequence: 1,
    render_class: "assistant_chat",
    role_label: "assistant",
    title: "",
    body: "hi",
    status: "running",
    stream_state: "streaming",
    ...overrides,
  };
}

describe("forkableTurnEndIds", () => {
  const firstAnswer = item({ id: "a1", stream_state: "complete", timeline_seq: 1 });
  const lastAnswer = item({ id: "a2", stream_state: "complete", timeline_seq: 2 });
  const nextUser = item({ id: "u2", render_class: "user_chat", timeline_seq: 3 });
  const nextAnswer = item({ id: "a3", stream_state: "complete", timeline_seq: 4 });

  it("keeps an omitted user turn forkable when a later user proves it ended", () => {
    expect([...forkableTurnEndIds([firstAnswer, lastAnswer, nextUser, nextAnswer], false, true)])
      .toEqual(["a2"]);
  });

  it("forks the leading turn only when it is complete", () => {
    expect([...forkableTurnEndIds([firstAnswer, lastAnswer], true, true)]).toEqual(["a2"]);
    expect([...forkableTurnEndIds([firstAnswer, lastAnswer], false, true)]).toEqual([]);
  });

  it("does not infer an omitted user turn without the flag", () => {
    expect([...forkableTurnEndIds([firstAnswer, nextUser, nextAnswer], true)]).toEqual(["a3"]);
    expect([...forkableTurnEndIds([firstAnswer], true, false)]).toEqual([]);
  });

  it("requires a completed answer with a timeline sequence in the leading turn", () => {
    expect([...forkableTurnEndIds([
      item({ id: "streaming", stream_state: "streaming", timeline_seq: 1 }),
      item({ id: "unsequenced", stream_state: "complete" }),
    ], true, true)]).toEqual([]);
  });
});

describe("isDisplayableTimelineItem", () => {
  it("hides streaming assistant text", () => {
    expect(
      isDisplayableTimelineItem(item({ render_class: "assistant_chat", stream_state: "streaming" })),
    ).toBe(false);
  });

  it("shows finalized assistant text", () => {
    expect(
      isDisplayableTimelineItem(item({ render_class: "assistant_chat", stream_state: "complete" })),
    ).toBe(true);
  });

  it("shows streaming reasoning text", () => {
    expect(
      isDisplayableTimelineItem(item({ render_class: "reasoning_card", stream_state: "streaming" })),
    ).toBe(true);
  });

  it("shows command card while running", () => {
    expect(
      isDisplayableTimelineItem(
        item({ render_class: "command_card", status: "running", stream_state: "streaming" }),
      ),
    ).toBe(true);
  });

  it("shows command card when complete", () => {
    expect(
      isDisplayableTimelineItem(
        item({ render_class: "command_card", status: "complete", stream_state: "complete" }),
      ),
    ).toBe(true);
  });

  it("shows user input", () => {
    expect(
      isDisplayableTimelineItem(item({ render_class: "user_chat", stream_state: "complete" })),
    ).toBe(true);
  });

  it("drops the status card claude's image note projects to", () => {
    // An image the agent read is already accounted for by its Read card; the
    // "[Image: original …]" note the provider appends is metadata, projected as
    // a status card, and must not appear as a chat row.
    expect(
      isDisplayableTimelineItem(
        item({
          render_class: "status_card",
          title: "Image",
          status: "complete",
          stream_state: "complete",
        }),
      ),
    ).toBe(false);
  });

  it("shows provider error cards", () => {
    expect(
      isDisplayableTimelineItem(
        item({ render_class: "error_card", status: "failed", stream_state: "complete" }),
      ),
    ).toBe(true);
  });
});

/**
 * A codex plan is not a new message — `raise_codex_plan_approval` lifts its
 * `detail` straight out of the newest `assistant_chat` item. Rendering both the
 * card and the message it was lifted from shows the same plan twice.
 */
describe("withoutPlanSource", () => {
  const PLAN = "## Step one\n\nDo the thing.";

  it("drops the assistant message a pending plan was lifted from", () => {
    const items = [
      item({ id: "a", body: "sure, planning", stream_state: "complete" }),
      item({ id: "b", body: PLAN, stream_state: "complete" }),
    ];
    expect(withoutPlanSource(items, PLAN).map((i) => i.id)).toEqual(["a"]);
  });

  it("keeps everything when no plan is pending", () => {
    const items = [item({ id: "b", body: PLAN, stream_state: "complete" })];
    expect(withoutPlanSource(items, null).map((i) => i.id)).toEqual(["b"]);
  });

  it("keeps a plan whose text the agent never said as a message", () => {
    // Claude's plan comes from the ExitPlanMode tool input, not from the
    // transcript, so usually nothing matches and nothing may be dropped.
    const items = [item({ id: "a", body: "on it", stream_state: "complete" })];
    expect(withoutPlanSource(items, PLAN).map((i) => i.id)).toEqual(["a"]);
  });

  it("drops only the copy the card was lifted from", () => {
    // If the agent genuinely repeated itself, the earlier message is still part
    // of the conversation — only the newest one became the card.
    const items = [
      item({ id: "a", body: PLAN, stream_state: "complete" }),
      item({ id: "b", body: "then", stream_state: "complete" }),
      item({ id: "c", body: PLAN, stream_state: "complete" }),
    ];
    expect(withoutPlanSource(items, PLAN).map((i) => i.id)).toEqual(["a", "b"]);
  });

  it("matches across incidental whitespace", () => {
    const items = [item({ id: "b", body: `${PLAN}\n`, stream_state: "complete" })];
    expect(withoutPlanSource(items, `  ${PLAN}  `)).toEqual([]);
  });

  it("never drops a user message that happens to quote the plan", () => {
    const items = [item({ id: "u", render_class: "user_chat", body: PLAN, stream_state: "complete" })];
    expect(withoutPlanSource(items, PLAN).map((i) => i.id)).toEqual(["u"]);
  });
});

describe("showsNewChatIntro", () => {
  it("shows on a genuinely empty thread", () => {
    expect(showsNewChatIntro(0, false)).toBe(true);
  });

  it("stays hidden once there are messages", () => {
    expect(showsNewChatIntro(2, false)).toBe(false);
  });

  it("stays hidden when the only message became the plan card", () => {
    // withoutPlanSource empties the list here; a chat awaiting plan approval is
    // the opposite of a new one.
    expect(showsNewChatIntro(0, true)).toBe(false);
  });
});

describe("timelineWindow", () => {
  const rows = Array.from({ length: 500 }, (_, i) => i);

  it("returns everything when the thread is shorter than the window", () => {
    expect(timelineWindow([1, 2, 3], 150)).toEqual({ visible: [1, 2, 3], hidden: 0 });
  });

  it("keeps the newest rows, because chat is read from the bottom", () => {
    const { visible, hidden } = timelineWindow(rows, 150);
    expect(visible).toHaveLength(150);
    expect(visible[0]).toBe(350);
    expect(visible.at(-1)).toBe(499);
    expect(hidden).toBe(350);
  });

  it("caps the DOM regardless of how long the chat gets", () => {
    const longer = Array.from({ length: 20_000 }, (_, i) => i);
    expect(timelineWindow(longer, 150).visible).toHaveLength(150);
  });

  it("reveals older rows as the window grows", () => {
    expect(timelineWindow(rows, 300).visible[0]).toBe(200);
    expect(timelineWindow(rows, 300).hidden).toBe(200);
  });

  it("hides nothing once the window covers the thread", () => {
    expect(timelineWindow(rows, 500)).toEqual({ visible: rows, hidden: 0 });
    expect(timelineWindow(rows, 900)).toEqual({ visible: rows, hidden: 0 });
  });

  it("treats a negative window as empty rather than slicing from the front", () => {
    expect(timelineWindow(rows, -10)).toEqual({ visible: [], hidden: 500 });
  });
});

describe("showsRunning", () => {
  const command = item({ render_class: "command_card", status: "running" });
  const background = item({ render_class: "background_card", status: "running" });

  it("stops a tool card spinning once the agent is idle", () => {
    expect(showsRunning(command, { idle: false, sessionAlive: true })).toBe(true);
    expect(showsRunning(command, { idle: true, sessionAlive: true })).toBe(false);
  });

  it("keeps a background task running after the turn ends, while the session lives", () => {
    expect(showsRunning(background, { idle: true, sessionAlive: true })).toBe(true);
    expect(showsRunning(background, { idle: true, sessionAlive: false })).toBe(false);
  });

  it("keeps a folded background subagent's Agent card running after the turn ends", () => {
    // #270 folds the task card into the Agent tool card, so the row the user
    // watches is a `tool_card` carrying the agent mark, not a background card.
    const agent = item({ render_class: "tool_card", status: "running", background_agent: true });
    expect(showsRunning(agent, { idle: false, sessionAlive: true })).toBe(true);
    expect(showsRunning(agent, { idle: true, sessionAlive: true })).toBe(true);
    expect(showsRunning(agent, { idle: true, sessionAlive: false })).toBe(false);
    const done = { ...agent, status: "completed" };
    expect(showsRunning(done, { idle: true, sessionAlive: true })).toBe(false);
  });

  it("agrees with the busy count on which rows are live background agents", () => {
    const rows = [
      item({ render_class: "tool_card", status: "running", background_agent: true }),
      item({ render_class: "background_card", status: "running", background_agent: true }),
      item({ render_class: "tool_card", status: "running" }),
    ];
    const idle = { idle: true, sessionAlive: true };
    expect(rows.filter((row) => showsRunning(row, idle)).length).toBe(activeSubagentCount(rows));
  });

  it("never spins a finished card", () => {
    const done = item({ render_class: "background_card", status: "failed" });
    expect(showsRunning(done, { idle: false, sessionAlive: true })).toBe(false);
  });
});

describe("timelineScrollSignature", () => {
  it("moves when a nested row grows in place, at any depth", () => {
    const outer = item({ id: "outer", render_class: "tool_card" });
    const inner = item({ id: "inner", render_class: "tool_card", parent_id: "outer" });
    const leaf = item({ id: "leaf", render_class: "command_card", parent_id: "inner", body: "a" });
    const before = nestTimelineItems([outer, inner, leaf]);
    const grown = nestTimelineItems([outer, inner, { ...leaf, body: "a\nb" }]);
    const finished = nestTimelineItems([outer, inner, { ...leaf, status: "completed" }]);

    const signature = (n: typeof before) => timelineScrollSignature(n.top, n.childrenOf);
    expect(signature(grown)).not.toBe(signature(before));
    expect(signature(finished)).not.toBe(signature(before));
    // Same content, same signature: follow-bottom does not fire for nothing.
    expect(signature(nestTimelineItems([outer, inner, leaf]))).toBe(signature(before));
  });
});

describe("nestTimelineItems", () => {
  it("puts a subagent's rows under the Agent card and keeps the rest in order", () => {
    const agent = item({ id: "agent", render_class: "tool_card" });
    const prompt = item({ id: "prompt", render_class: "subagent_card", parent_id: "agent" });
    const call = item({ id: "call", render_class: "command_card", parent_id: "agent" });
    const answer = item({ id: "answer", render_class: "assistant_chat" });

    const nested = nestTimelineItems([agent, prompt, call, answer]);

    expect(nested.top.map((row) => row.id)).toEqual(["agent", "answer"]);
    expect(nested.childrenOf.get("agent")?.map((row) => row.id)).toEqual(["prompt", "call"]);
  });

  it("keeps a row whose parent is not in the list rather than losing it", () => {
    const orphan = item({ id: "orphan", render_class: "command_card", parent_id: "gone" });
    expect(nestTimelineItems([orphan]).top).toEqual([orphan]);
  });

  it("nests a subagent's own subagent under its card", () => {
    const outer = item({ id: "outer", render_class: "tool_card" });
    const inner = item({ id: "inner", render_class: "tool_card", parent_id: "outer" });
    const leaf = item({ id: "leaf", render_class: "command_card", parent_id: "inner" });

    const nested = nestTimelineItems([outer, inner, leaf]);

    expect(nested.top.map((row) => row.id)).toEqual(["outer"]);
    expect(nested.childrenOf.get("inner")?.map((row) => row.id)).toEqual(["leaf"]);
  });
});
