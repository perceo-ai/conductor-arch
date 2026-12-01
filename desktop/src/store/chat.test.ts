// @vitest-environment node
import { describe, expect, it, vi } from "vitest";

async function freshChatStore() {
  vi.resetModules();
  return import("./chat");
}

function emptySnapshot(threadId: number) {
  return {
    thread_id: threadId,
    messages: [],
    events: [],
    provider_events: [],
    queued_inputs: [],
    live_session: undefined,
  };
}

describe("chatStore optimistic messages", () => {
  it("keeps a pending user message visible when a stale snapshot arrives", async () => {
    const { chatStore, timelineItemsForSlice } = await freshChatStore();
    chatStore.optimisticAppend(7, {
      id: -1,
      role: "user",
      content: "fix the disappearing send",
      source: "desktop_optimistic",
    });

    chatStore.applySnapshot(emptySnapshot(7));

    expect(timelineItemsForSlice(chatStore.slice(7)).map((item) => item.body)).toEqual([
      "fix the disappearing send",
    ]);
    expect(timelineItemsForSlice(chatStore.slice(7))[0]).toMatchObject({
      render_class: "user_chat",
      status: "pending",
    });
  });

  it("removes the pending copy once the persisted user message is in the snapshot", async () => {
    const { chatStore, timelineItemsForSlice } = await freshChatStore();
    chatStore.optimisticAppend(7, {
      id: -1,
      role: "user",
      content: "run tests",
      source: "desktop_optimistic",
    });

    chatStore.applySnapshot({
      ...emptySnapshot(7),
      messages: [{ id: 42, role: "user", content: "run tests", source: "user_send" }],
    });

    expect(chatStore.slice(7).pendingMessages).toEqual([]);
    expect(timelineItemsForSlice(chatStore.slice(7)).map((item) => item.id)).toEqual(["msg-42"]);
  });

  it("does not drop a repeated pending message because an older matching body exists", async () => {
    const { chatStore, timelineItemsForSlice } = await freshChatStore();
    chatStore.applySnapshot({
      ...emptySnapshot(7),
      messages: [{ id: 41, role: "user", content: "repeat me", source: "user_send" }],
    });
    chatStore.optimisticAppend(7, {
      id: -1,
      role: "user",
      content: "repeat me",
      source: "desktop_optimistic",
    });

    chatStore.applySnapshot({
      ...emptySnapshot(7),
      messages: [{ id: 41, role: "user", content: "repeat me", source: "user_send" }],
    });

    expect(chatStore.slice(7).pendingMessages.map((m) => m.id)).toEqual([-1]);
    expect(timelineItemsForSlice(chatStore.slice(7)).map((item) => item.id)).toEqual([
      "msg-41",
      "msg--1",
    ]);
  });

  it("retires only one pending duplicate per newly persisted matching message", async () => {
    const { chatStore } = await freshChatStore();
    chatStore.optimisticAppend(7, {
      id: -1,
      role: "user",
      content: "same",
      source: "desktop_optimistic",
    });
    chatStore.optimisticAppend(7, {
      id: -2,
      role: "user",
      content: "same",
      source: "desktop_optimistic",
    });

    chatStore.applySnapshot({
      ...emptySnapshot(7),
      messages: [{ id: 42, role: "user", content: "same", source: "user_send" }],
    });

    expect(chatStore.slice(7).pendingMessages.map((m) => m.id)).toEqual([-2]);
  });

  it("keeps pending user input visible beside structured projection items", async () => {
    const { chatStore, timelineItemsForSlice } = await freshChatStore();
    chatStore.setProjection(7, [
      {
        id: "provider-turn-1",
        sequence: 1,
        render_class: "reasoning_card",
        role_label: "reasoning",
        title: "Thinking",
        body: "Inspecting the failing request.",
        status: "running",
        stream_state: "streaming",
      },
    ]);
    chatStore.optimisticAppend(7, {
      id: -1,
      role: "user",
      content: "why did my message disappear?",
      source: "desktop_optimistic",
    });

    expect(timelineItemsForSlice(chatStore.slice(7)).map((item) => item.body)).toEqual([
      "Inspecting the failing request.",
      "why did my message disappear?",
    ]);
  });
});

describe("chatStore approval mode", () => {
  it("reads an unset column as off, which is every thread before the opt-in", async () => {
    const { chatStore } = await freshChatStore();

    chatStore.applySnapshot(emptySnapshot(7));
    expect(chatStore.slice(7).approvalMode).toBe(false);

    chatStore.applySnapshot({ ...emptySnapshot(7), approval_mode: undefined });
    expect(chatStore.slice(7).approvalMode).toBe(false);
  });

  it("reads any stored mode as on", async () => {
    const { chatStore } = await freshChatStore();

    chatStore.applySnapshot({ ...emptySnapshot(7), approval_mode: "default" });
    expect(chatStore.slice(7).approvalMode).toBe(true);

    // The column stores a mode string so acceptEdits can land later without a
    // migration; the toggle is on for anything that is not unset.
    chatStore.applySnapshot({ ...emptySnapshot(7), approval_mode: "acceptEdits" });
    expect(chatStore.slice(7).approvalMode).toBe(true);
  });

  it("lets a snapshot turn the toggle back off", async () => {
    const { chatStore } = await freshChatStore();

    chatStore.setApprovalMode(7, true);
    expect(chatStore.slice(7).approvalMode).toBe(true);

    // The snapshot is the source of truth: an optimistic flip that never
    // reached the database must not survive the next refresh.
    chatStore.applySnapshot(emptySnapshot(7));
    expect(chatStore.slice(7).approvalMode).toBe(false);
  });
});

describe("chatStore keyed list refresh", () => {
  function row(id: string, body: string, extra: Record<string, unknown> = {}) {
    return {
      id,
      sequence: 0,
      render_class: "command_card",
      role_label: "assistant",
      title: id,
      body,
      status: "complete",
      stream_state: "complete",
      ...extra,
    };
  }

  it("updates a changed row in place and keeps every row's identity", async () => {
    const { chatStore } = await freshChatStore();
    chatStore.setProjection(1, [row("a", "1"), row("b", "2")]);
    const before = [...chatStore.slice(1).projection];
    chatStore.setProjection(1, [row("a", "1"), row("b", "2 more")]);
    const after = chatStore.slice(1).projection;
    expect(after.map((r) => r.body)).toEqual(["1", "2 more"]);
    expect(after[0]).toBe(before[0]);
    expect(after[1]).toBe(before[1]);
  });

  it("appends new rows and drops fields a row no longer carries", async () => {
    const { chatStore } = await freshChatStore();
    chatStore.setProjection(1, [row("a", "1", { parent_id: "p" })]);
    chatStore.setProjection(1, [row("a", "1"), row("b", "2")]);
    const after = chatStore.slice(1).projection;
    expect(after.map((r) => r.id)).toEqual(["a", "b"]);
    expect(after[0].parent_id).toBeUndefined();
  });

  it("falls back to a full reconcile when rows were removed or reordered", async () => {
    const { chatStore } = await freshChatStore();
    chatStore.setProjection(1, [row("a", "1"), row("b", "2"), row("c", "3")]);
    chatStore.setProjection(1, [row("b", "2"), row("c", "3"), row("d", "4")]);
    expect(chatStore.slice(1).projection.map((r) => r.id)).toEqual(["b", "c", "d"]);
    chatStore.setProjection(1, [row("c", "3")]);
    expect(chatStore.slice(1).projection.map((r) => r.id)).toEqual(["c"]);
  });

  it("refreshes snapshot messages through the same path", async () => {
    const { chatStore } = await freshChatStore();
    const message = (id: number, content: string) => ({ id, role: "assistant", content, source: "x" });
    chatStore.applySnapshot({ ...emptySnapshot(3), messages: [message(1, "a")] });
    const first = chatStore.slice(3).messages[0];
    chatStore.applySnapshot({ ...emptySnapshot(3), messages: [message(1, "a"), message(2, "b")] });
    expect(chatStore.slice(3).messages.map((m) => m.content)).toEqual(["a", "b"]);
    expect(chatStore.slice(3).messages[0]).toBe(first);
    chatStore.applySnapshot({ ...emptySnapshot(3), messages: [message(2, "b")] });
    expect(chatStore.slice(3).messages.map((m) => m.id)).toEqual([2]);
  });
});
