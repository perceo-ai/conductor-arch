// @vitest-environment node
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

interface MockApi {
  request: ReturnType<typeof vi.fn>;
  notify: ReturnType<typeof vi.fn>;
  log: ReturnType<typeof vi.fn>;
}

let api: MockApi;

beforeEach(() => {
  vi.resetModules();
  api = {
    request: vi.fn(async (req: { type: string; thread_id?: number }) => {
      if (req.type === "get_chat_snapshot") {
        return {
          type: "chat_snapshot",
          snapshot: {
            thread_id: req.thread_id,
            messages: [],
            events: [],
            provider_events: [],
            queued_inputs: [],
            live_session: undefined,
          },
        };
      }
      if (req.type === "get_chat_projection") {
        return { type: "chat_projection", thread_id: req.thread_id, items: [] };
      }
      if (req.type === "list_workspaces") return { type: "workspaces", workspaces: [] };
      return { type: "ack" };
    }),
    notify: vi.fn(async () => ({ ok: true })),
    log: vi.fn(),
  };
  (globalThis as unknown as { window: { archductor: MockApi } }).window = { archductor: api };
});

afterEach(() => {
  delete (globalThis as { window?: unknown }).window;
});

/**
 * Mirror CommandCenter's focused-pane effect: re-point the layout whenever the
 * selected workspace changes. A real effect rather than a manual call, because
 * the bug it pins is ordering — the effect runs synchronously inside
 * nav.renameWorkspace(), before anything after that line.
 */
async function showLayoutForSelectedWorkspace() {
  const { createEffect, createRoot, on } = await import("solid-js");
  const { nav } = await import("./nav");
  const { layoutPresetsStore } = await import("./layoutPresets");
  return createRoot((dispose) => {
    createEffect(
      on(nav.selectedWorkspace, (workspace) => {
        if (workspace) layoutPresetsStore.applyForWorkspace(workspace);
      }),
    );
    return dispose;
  });
}

describe("loadThread", () => {
  it("pulls a pending ask and plan state that arrived before this window opened", async () => {
    api.request.mockImplementation(async (req: { type: string; thread_id?: number }) => {
      if (req.type === "get_chat_snapshot") {
        return {
          type: "chat_snapshot",
          snapshot: {
            thread_id: req.thread_id,
            messages: [],
            events: [],
            provider_events: [],
            queued_inputs: [],
          },
        };
      }
      if (req.type === "get_chat_projection") {
        return { type: "chat_projection", thread_id: req.thread_id, items: [] };
      }
      if (req.type === "list_provider_interactions") {
        return {
          type: "provider_interactions",
          interactions: [
            {
              id: "ask-1",
              provider_key: "claude",
              workspace: "berlin",
              thread_id: 9,
              session_id: 3,
              kind: "plan_approval",
              title: "Plan ready for review",
              detail: "# Plan",
              questions: [],
              status: "pending",
            },
          ],
        };
      }
      if (req.type === "get_chat_plan") {
        return {
          type: "chat_plan",
          thread_id: req.thread_id,
          plan_mode: true,
          plan_path: ".context/plans/thread-9-abc.md",
        };
      }
      return { type: "ack" };
    });

    const { loadThread } = await import("./reducer");
    const { interactionsStore } = await import("./interactions");
    const { chatStore } = await import("./chat");

    loadThread(9);
    await new Promise((resolve) => setTimeout(resolve, 10));

    // An unanswered ask with no event left to replay is a hung agent the user
    // cannot see.
    expect(interactionsStore.pending(9)?.id).toBe("ask-1");
    expect(chatStore.slice(9).planMode).toBe(true);
    expect(chatStore.slice(9).planPath).toBe(".context/plans/thread-9-abc.md");
  });
});

describe("applyEvent terminal screens", () => {
  it("reads a busy shell's screen one request at a time, with one more behind it", async () => {
    const answers: Array<(screen: string) => void> = [];
    api.request.mockImplementation(async (req: { type: string }) => {
      if (req.type !== "get_session_screen") return { type: "ack" };
      const screen = await new Promise<string>((resolve) => answers.push(resolve));
      return { type: "session_screen", session_id: 7, screen };
    });
    const { applyEvent } = await import("./reducer");
    const reads = () =>
      api.request.mock.calls.filter(([req]) => req.type === "get_session_screen").length;

    // A burst of output: five screens announced before the first read answers.
    for (let i = 0; i < 5; i += 1) applyEvent({ type: "session_screen_updated", session_id: 7 });
    await vi.waitFor(() => expect(reads()).toBe(1));

    // The answer lets exactly one more read go, for everything that changed
    // meanwhile; nothing is waiting behind that one.
    answers[0]("$ one");
    await vi.waitFor(() => expect(reads()).toBe(2));
    answers[1]("$ two");
    await Promise.resolve();
    await Promise.resolve();
    expect(reads()).toBe(2);

    // And the next change is read again.
    applyEvent({ type: "session_screen_updated", session_id: 7 });
    await vi.waitFor(() => expect(reads()).toBe(3));
  });
});

describe("applyEvent plan mode", () => {
  it("tracks plan mode and the plan file for the chat", async () => {
    const { applyEvent } = await import("./reducer");
    const { chatStore } = await import("./chat");

    applyEvent({ type: "chat_plan_updated", thread_id: 4, plan_mode: true });
    expect(chatStore.slice(4).planMode).toBe(true);
    expect(chatStore.slice(4).planPath).toBeNull();

    // Approving a plan leaves plan mode but keeps the plan it will build from.
    applyEvent({
      type: "chat_plan_updated",
      thread_id: 4,
      plan_mode: false,
      plan_path: ".context/plans/thread-4-abc.md",
    });
    expect(chatStore.slice(4).planMode).toBe(false);
    expect(chatStore.slice(4).planPath).toBe(".context/plans/thread-4-abc.md");
  });
});

describe("applyEvent session failures", () => {
  it("surfaces a session error on its chat and clears it when the session comes back", async () => {
    const { applyEvent } = await import("./reducer");
    const { chatStore } = await import("./chat");

    applyEvent({
      type: "session_error",
      session_id: 5,
      thread_id: 3,
      message: "codex exited before it was ready",
    });
    expect(chatStore.slice(3).phase).toEqual({
      kind: "failed",
      message: "codex exited before it was ready",
    });

    applyEvent({ type: "session_ready", session_id: 6, thread_id: 3 });
    expect(chatStore.slice(3).phase).toEqual({ kind: "ready" });
    expect(chatStore.slice(3).session?.ready).toBe(true);
  });
});

describe("applyEvent chat attention", () => {
  it("flags a finished turn whichever chat is selected; seeing it is what clears the flag", async () => {
    const { applyEvent } = await import("./reducer");
    const { chatStore } = await import("./chat");
    const { nav } = await import("./nav");
    const live = { session_id: 11, status: "running", runtime_state: "streaming", ready: false };

    nav.selectChatThread(1);
    chatStore.setSession(1, live);
    chatStore.setSession(2, live);
    applyEvent({ type: "turn_completed", session_id: 11, thread_id: 2, status: "success" });
    applyEvent({ type: "turn_completed", session_id: 11, thread_id: 1, status: "success" });
    await vi.waitFor(() => {
      expect(chatStore.slice(2).completedTurnAttention).toBe(true);
      expect(chatStore.slice(1).completedTurnAttention).toBe(true);
    });
  });
});

describe("applyEvent native notifications", () => {
  it("notifies unless the finished chat is the one on screen", async () => {
    const { applyEvent } = await import("./reducer");
    const { nav } = await import("./nav");
    const { threadsStore } = await import("./threads");

    threadsStore.setThreads("antix", [
      {
        id: 2,
        provider: "claude",
        title: "fix the parser",
        status: "idle",
        model: "claude-opus-5",
        fast_mode: false,
        updated_at: "1",
      },
    ]);
    nav.setWindowFocused(true);
    nav.selectWorkspace("antix");
    nav.selectChatThread(2);

    // The chat you are looking at narrates its own turn ending.
    applyEvent({ type: "turn_completed", session_id: 11, thread_id: 2, status: "success" });
    expect(api.notify).not.toHaveBeenCalled();

    // A turn finishing in a chat that is not on screen is the whole reason to
    // run several at once, focused window or not.
    applyEvent({ type: "turn_completed", session_id: 12, thread_id: 7, status: "success" });
    expect(api.notify).toHaveBeenCalledTimes(1);

    nav.setWindowFocused(false);
    applyEvent({
      type: "turn_completed",
      session_id: 11,
      thread_id: 2,
      status: "success",
      duration_ms: 252_000,
    });
    expect(api.notify).toHaveBeenCalledTimes(2);
    // The thread list supplies the workspace, title and model.
    expect(api.notify).toHaveBeenLastCalledWith({
      id: "turn-11-2-success",
      title: "antix \u00b7 fix the parser",
      body: "Done in 4m 12s \u00b7 Claude Opus 5",
    });
  });
});

describe("applyEvent Archductors", () => {
  it("stays quiet for a turn ending in the Archductor chat on screen, not for one behind it", async () => {
    const { applyEvent } = await import("./reducer");
    const { nav } = await import("./nav");
    nav.setWindowFocused(true);
    nav.selectWorkspace("antix");
    nav.selectChatThread(2);
    nav.selectArchductor(1);
    nav.setArchductorThread(40);

    applyEvent({ type: "turn_completed", session_id: 11, thread_id: 40, status: "success" });
    expect(api.notify).not.toHaveBeenCalled();
    // The workspace chat is not on screen while the Archductor page is open.
    applyEvent({ type: "turn_completed", session_id: 12, thread_id: 2, status: "success" });
    expect(api.notify).toHaveBeenCalledTimes(1);
  });

  it("re-reads the Archductor list on archductors_changed", async () => {
    const { applyEvent } = await import("./reducer");
    applyEvent({ type: "archductors_changed" });
    await vi.waitFor(() =>
      expect(api.request).toHaveBeenCalledWith(expect.objectContaining({ type: "list_archductors" })),
    );
  });
});

describe("applyEvent workspace renames", () => {
  it("follows a server-side rename so the open workspace does not go blank", async () => {
    const { applyEvent } = await import("./reducer");
    const { nav } = await import("./nav");

    nav.selectWorkspace("berlin");
    applyEvent({ type: "workspace_renamed", old_name: "berlin", new_name: "billing-webhook-fix" });

    expect(nav.selectedWorkspace()).toBe("billing-webhook-fix");
  });

  it("keeps the layout on screen when the open workspace is renamed server-side", async () => {
    const request = api.request.getMockImplementation()!;
    api.request.mockImplementation(async (req: { type: string; thread_id?: number }) =>
      req.type === "list_layout_presets" ? { type: "layout_presets", presets: [] } : request(req),
    );
    const { applyEvent } = await import("./reducer");
    const { nav } = await import("./nav");
    const { prefsStore } = await import("./prefs");
    const { layoutPresetsStore } = await import("./layoutPresets");
    prefsStore.setWorkspacePreset(nav.tabRealm(), "berlin", "review");
    nav.selectWorkspace("berlin");
    await layoutPresetsStore.load(undefined, "berlin");
    const dispose = await showLayoutForSelectedWorkspace();
    expect(layoutPresetsStore.activeId()).toBe("review");

    applyEvent({ type: "workspace_renamed", old_name: "berlin", new_name: "billing-webhook-fix" });

    expect(layoutPresetsStore.activeId()).toBe("review");
    expect(prefsStore.workspacePreset(nav.tabRealm(), "billing-webhook-fix")).toBe("review");
    dispose();
  });

  it("leaves selection alone when a different workspace is renamed", async () => {
    const { applyEvent } = await import("./reducer");
    const { nav } = await import("./nav");

    nav.selectWorkspace("berlin");
    applyEvent({ type: "workspace_renamed", old_name: "oslo", new_name: "parser-cleanup" });

    expect(nav.selectedWorkspace()).toBe("berlin");
  });
});

describe("applyEvent attention invalidation", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("refreshes the attention queue on inventory_changed (a merged PR, say)", async () => {
    // `inventory_changed` fires for both PR refreshes and workspace updates,
    // either of which can flip `pr_open`/`diff_ready`/`checks_failed`. It was
    // missing from the invalidation set, so Attention kept a merged PR's
    // workspace reading as waiting-for-review until something unrelated
    // happened to invalidate the cache.
    vi.useFakeTimers();
    const { applyEvent } = await import("./reducer");
    const { attentionStore, ATTENTION_DEBOUNCE_MS } = await import("./attention");

    api.request.mockImplementation(async (req: { type: string }) => {
      if (req.type === "list_attention") {
        return { type: "attention", queue: { generated_at: "now", items: [] } };
      }
      return { type: "ack" };
    });

    const unwatch = attentionStore.watch();
    await vi.advanceTimersByTimeAsync(0);
    const attentionCallsAfterOpen = api.request.mock.calls.filter(
      (call) => (call[0] as { type: string }).type === "list_attention",
    ).length;
    expect(attentionCallsAfterOpen).toBeGreaterThan(0);

    applyEvent({ type: "inventory_changed", scope: "workspaces", workspace: "antix" });
    await vi.advanceTimersByTimeAsync(ATTENTION_DEBOUNCE_MS + 1);

    const attentionCallsAfterEvent = api.request.mock.calls.filter(
      (call) => (call[0] as { type: string }).type === "list_attention",
    ).length;
    expect(attentionCallsAfterEvent).toBeGreaterThan(attentionCallsAfterOpen);

    unwatch();
    attentionStore.reset();
  });
});

describe("projection window", () => {
  it("asks for the newest window rather than the whole timeline", async () => {
    const { loadThread } = await import("./reducer");
    const { TIMELINE_WINDOW_SIZE } = await import("@/lib/timeline");

    loadThread(4);
    await vi.waitFor(() => {
      expect(
        api.request.mock.calls.some(
          (call) => (call[0] as { type: string }).type === "get_chat_projection",
        ),
      ).toBe(true);
    });

    const pull = api.request.mock.calls
      .map((call) => call[0] as { type: string; limit?: number })
      .find((req) => req.type === "get_chat_projection");
    expect(pull?.limit).toBe(TIMELINE_WINDOW_SIZE);
  });

  it("widens one thread's window a step at a time, and leaves other threads alone", async () => {
    const { loadThread, expandThreadProjection } = await import("./reducer");
    const { TIMELINE_WINDOW_SIZE, TIMELINE_WINDOW_STEP } = await import("@/lib/timeline");

    const limitsFor = (threadId: number) =>
      api.request.mock.calls
        .map((call) => call[0] as { type: string; thread_id?: number; limit?: number })
        .filter((req) => req.type === "get_chat_projection" && req.thread_id === threadId)
        .map((req) => req.limit);

    expandThreadProjection(5);
    await vi.waitFor(() => expect(limitsFor(5).length).toBeGreaterThan(0));
    expect(limitsFor(5).at(-1)).toBe(TIMELINE_WINDOW_SIZE + TIMELINE_WINDOW_STEP);

    expandThreadProjection(5);
    await vi.waitFor(() =>
      expect(limitsFor(5).at(-1)).toBe(TIMELINE_WINDOW_SIZE + 2 * TIMELINE_WINDOW_STEP),
    );

    // A reader who scrolled back in one chat has not asked anything of another.
    loadThread(6);
    await vi.waitFor(() => expect(limitsFor(6).length).toBeGreaterThan(0));
    expect(limitsFor(6).at(-1)).toBe(TIMELINE_WINDOW_SIZE);
  });

  it("records how many top-level rows the thread has, so earlier ones stay reachable", async () => {
    api.request.mockImplementation(async (req: { type: string; thread_id?: number }) => {
      if (req.type === "get_chat_snapshot") {
        return {
          type: "chat_snapshot",
          snapshot: {
            thread_id: req.thread_id,
            messages: [],
            events: [],
            provider_events: [],
            queued_inputs: [],
          },
        };
      }
      if (req.type === "get_chat_projection") {
        return {
          type: "chat_projection",
          thread_id: req.thread_id,
          items: [],
          total_top_level: 4096,
          active_subagent_count: 1,
          leading_user_turn: true,
        };
      }
      return { type: "ack" };
    });

    const { loadThread } = await import("./reducer");
    const { chatStore } = await import("./chat");

    loadThread(7);
    await vi.waitFor(() => expect(chatStore.slice(7).projectionTotal).toBe(4096));
    expect(chatStore.slice(7).projectionActiveSubagents).toBe(1);
    expect(chatStore.slice(7).projectionLeadingUserTurn).toBe(true);
  });
});
