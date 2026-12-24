// @vitest-environment node
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

// Covers the startup flow introduced in App.onMount → startStore():
// serialize concurrent init, reset on failure so a later call retries, and the
// connectEvents listener cleanup on ensureEvents rejection. These are the
// behaviors flagged in review; they're testable at the store/bridge layer
// without rendering the Solid component (no jsdom needed — we stub the preload
// bridge that the renderer would normally receive from Electron).

interface MockApi {
  request: ReturnType<typeof vi.fn>;
  ensureEvents: ReturnType<typeof vi.fn>;
  onEvent: ReturnType<typeof vi.fn>;
  onWindowFocus: ReturnType<typeof vi.fn>;
  onEventsReconnected: ReturnType<typeof vi.fn>;
  pathExists: ReturnType<typeof vi.fn>;
  window: { minimize: () => void; toggleMaximize: () => void; close: () => void };
}

// Node's own localStorage global is unusable in vitest; startup persists tabs
// through it, so give the file a working in-memory one.
const storage = new Map<string, string>();
vi.stubGlobal("localStorage", {
  getItem: (key: string) => storage.get(key) ?? null,
  setItem: (key: string, value: string) => void storage.set(key, value),
  removeItem: (key: string) => void storage.delete(key),
});

let offEvent: ReturnType<typeof vi.fn>;
let api: MockApi;

const workspaceSummary = (id: number, name: string, status = "active") => ({
  id,
  name,
  repository_name: "demo",
  path: `/tmp/${name}`,
  branch: name,
  base_ref: "main",
  status,
  open_todos: 0,
  active_sessions: 0,
  run_running: false,
  changed_files: 0,
  diff_additions: 0,
  diff_deletions: 0,
  updated_at: "2026-08-18T00:00:00Z",
});

beforeEach(() => {
  vi.resetModules();
  storage.clear();
  offEvent = vi.fn();
  api = {
    request: vi.fn(async () => ({ type: "workspaces", workspaces: [] })),
    ensureEvents: vi.fn(async () => ({ ok: true })),
    onEvent: vi.fn(() => offEvent),
    onWindowFocus: vi.fn(() => () => {}),
    onEventsReconnected: vi.fn(() => () => {}),
    pathExists: vi.fn(async () => ({ exists: true })),
    window: { minimize: () => {}, toggleMaximize: () => {}, close: () => {} },
  };
  (globalThis as unknown as { window: { archductor: MockApi } }).window = { archductor: api };
});

afterEach(() => {
  delete (globalThis as { window?: unknown }).window;
});

describe("startStore", () => {
  it("shares one in-flight init across concurrent callers", async () => {
    const { startStore } = await import("./index");
    const a = startStore();
    const b = startStore();
    expect(a).toBe(b);
    await a;
    // ensureEvents (the subscribe handshake) ran exactly once for both callers.
    expect(api.ensureEvents).toHaveBeenCalledTimes(1);
  });

  it("loads startup inventory through one archcar snapshot request", async () => {
    api.request.mockImplementation(async (req: { type: string }) => {
      if (req.type === "get_inventory_snapshot") {
        return {
          type: "inventory_snapshot",
          repositories: [],
          workspaces: [],
          chat_threads: {},
        };
      }
      if (req.type === "list_layout_presets") {
        return { type: "layout_presets", presets: [] };
      }
      return { type: "ack" };
    });
    const { startStore } = await import("./index");

    await startStore();

    expect(api.request).toHaveBeenCalledWith({ type: "get_inventory_snapshot" });
    expect(api.request).toHaveBeenCalledWith({ type: "list_layout_presets" });
    expect(api.request).not.toHaveBeenCalledWith({ type: "list_workspaces" });
    expect(api.request).not.toHaveBeenCalledWith({ type: "list_repositories" });
  });

  it("resets after a failed init so a later call retries", async () => {
    api.ensureEvents.mockRejectedValueOnce(new Error("daemon down"));
    const { startStore } = await import("./index");

    await expect(startStore()).rejects.toThrow("daemon down");
    // Failure must not leak the event listener registered in connectEvents.
    expect(offEvent).toHaveBeenCalledTimes(1);

    // A subsequent call re-attempts (memo was cleared) and now succeeds.
    await expect(startStore()).resolves.toBeUndefined();
    expect(api.ensureEvents).toHaveBeenCalledTimes(2);
  });
});

describe("startStore: tab realm when a workspace opens during startup", () => {
  /**
   * startStore awaits the saved-client list before deciding whether to restore
   * tabs. A workspace the user opens in that gap wins over the saved tabs, so
   * the restore is skipped — but persistence must still point at the active
   * daemon's realm, not stay on the "local" default.
   */
  async function openTabWhileClientsLoad(result: Record<string, unknown>) {
    let resolveList!: (value: unknown) => void;
    const clientsList = vi.fn(
      () => new Promise((resolve) => {
        resolveList = resolve;
      }),
    );
    (api as unknown as { clientsList: typeof clientsList }).clientsList = clientsList;
    api.request.mockImplementation(async (req: { type: string }) => {
      if (req.type === "get_inventory_snapshot") {
        return {
          type: "inventory_snapshot",
          repositories: [],
          workspaces: [workspaceSummary(1, "alpha")],
          chat_threads: {},
        };
      }
      if (req.type === "list_layout_presets") return { type: "layout_presets", presets: [] };
      return { type: "ack" };
    });
    const { startStore, nav } = await import("./index");

    const started = startStore();
    // Startup is now parked on the client list: the user clicks a workspace.
    await vi.waitFor(() => expect(clientsList).toHaveBeenCalled());
    nav.selectWorkspace("alpha");
    resolveList({ ok: true, clients: [], ...result });
    await started;

    // The user's workspace survived (the restore was skipped)...
    expect(nav.workspacePanes().panes.map((pane) => pane.workspace)).toEqual(["alpha"]);
    return nav;
  }

  it("points persistence at the saved client's realm", async () => {
    const nav = await openTabWhileClientsLoad({ activeId: "devbox" });
    expect(nav.tabRealm()).toBe("client:devbox");
    // ...and what is already on screen is saved under it, not just future panes.
    const { loadPaneRealm } = await import("@/lib/panePersistence");
    expect(loadPaneRealm("client:devbox")?.panes.map((pane) => pane.workspace)).toEqual(["alpha"]);
    // The click that landed before the realm was known wrote nothing under the
    // real local machine's key (it used to, via the shared "local" string).
    expect(loadPaneRealm("local")).toBeNull();
  });

  it("points persistence at the environment-pinned daemon's realm", async () => {
    const nav = await openTabWhileClientsLoad({ activeId: null, envAddress: "office:7420" });
    expect(nav.tabRealm()).toBe("env:office:7420");
    const { loadPaneRealm } = await import("@/lib/panePersistence");
    expect(loadPaneRealm("env:office:7420")?.panes.map((pane) => pane.workspace)).toEqual(["alpha"]);
  });
});

describe("refreshInventory: missing-on-disk repositories", () => {
  const repoSummary = (id: number, name: string, root: string) => ({
    id,
    name,
    root_path: root,
    default_branch: "main",
    remote_name: "origin",
    active_workspaces: 0,
    total_workspaces: 0,
  });

  beforeEach(() => {
    api.request.mockImplementation(async (req: { type: string }) => {
      if (req.type === "list_repositories") {
        return {
          type: "repositories",
          repositories: [
            repoSummary(1, "here", "/exists/here"),
            repoSummary(2, "gone", "/deleted/gone"),
          ],
        };
      }
      return { type: "workspaces", workspaces: [] };
    });
    api.pathExists.mockImplementation(async (p: string) => ({
      exists: p === "/exists/here",
    }));
  });

  it("keeps repos whose root is missing visible so they can be removed", async () => {
    const { refreshInventory, repositoriesStore } = await import("./index");
    await refreshInventory();

    // A missing-on-disk repo stays in the sidebar (not hidden) so the user can
    // remove the dead project via the right-click "Remove project" action.
    expect(repositoriesStore.state.order).toEqual(["here", "gone"]);
    expect(repositoriesStore.row("gone")).toBeTruthy();
    // refreshInventory itself does not send any destructive remove_repository RPC.
    expect(api.request).not.toHaveBeenCalledWith(
      expect.objectContaining({ type: "remove_repository" }),
    );
  });

  it("refreshes chat tabs for every active workspace after inventory loads", async () => {
    api.request.mockImplementation(async (req: { type: string; workspace?: string }) => {
      if (req.type === "list_workspaces") {
        return {
          type: "workspaces",
          workspaces: [
            workspaceSummary(1, "alpha"),
            workspaceSummary(2, "beta"),
            workspaceSummary(3, "old", "archived"),
          ],
        };
      }
      if (req.type === "list_repositories") return { type: "repositories", repositories: [] };
      if (req.type === "list_chat_threads") {
        return {
          type: "chat_threads",
          workspace: req.workspace,
          threads: [
            {
              id: req.workspace === "alpha" ? 10 : 20,
              provider: "codex",
              title: "Chat",
              status: "active",
              updated_at: "2026-08-18T00:00:00Z",
            },
          ],
        };
      }
      return { type: "ack" };
    });

    const { refreshInventory, threadsStore } = await import("./index");
    await refreshInventory();

    expect(api.request).toHaveBeenCalledWith({ type: "list_chat_threads", workspace: "alpha" });
    expect(api.request).toHaveBeenCalledWith({ type: "list_chat_threads", workspace: "beta" });
    expect(api.request).not.toHaveBeenCalledWith({ type: "list_chat_threads", workspace: "old" });
    expect(threadsStore.workspaceForThread(10)).toBe("alpha");
    expect(threadsStore.workspaceForThread(20)).toBe("beta");
  });
});

describe("catching up on events that were missed", () => {
  const thread = (id: number, status = "active") => ({
    id,
    provider: "codex",
    title: `Chat ${id}`,
    status,
    fast_mode: false,
    updated_at: "2026-08-18T00:00:00Z",
  });

  /** The chat RPCs a resync of one thread fires. */
  const chatPulls = (calls: unknown[][]) =>
    calls
      .map((call) => call[0] as { type: string; thread_id?: number })
      .filter((req) => req.type === "get_chat_projection");

  function answerEverything() {
    api.request.mockImplementation(async (req: { type: string; thread_id?: number }) => {
      if (req.type === "get_inventory_snapshot") {
        return { type: "inventory_snapshot", repositories: [], workspaces: [], chat_threads: {} };
      }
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
          items: [{
            id: `item-${req.thread_id}`,
            sequence: 1,
            render_class: "assistant_chat",
            role_label: "assistant",
            title: "",
            body: `updated-${req.thread_id}`,
            status: "complete",
            stream_state: "complete",
          }],
        };
      }
      return { type: "ack" };
    });
  }

  it("re-reads the open chats when the event stream comes back", async () => {
    answerEverything();
    const { startStore, resyncOpenChats, threadsStore } = await import("./index");
    const { chatStore } = await import("./chat");
    await startStore();

    // A tab is open on this chat.
    threadsStore.setMany({ alpha: [thread(12)] });
    chatStore.slice(12);
    const before = chatPulls(api.request.mock.calls).length;

    const reconnected = api.onEventsReconnected.mock.calls[0]?.[0] as (() => void) | undefined;
    expect(reconnected).toBeTypeOf("function");
    reconnected!();

    await vi.waitFor(() => {
      const pulls = chatPulls(api.request.mock.calls);
      expect(pulls.length).toBeGreaterThan(before);
      expect(pulls.some((req) => req.thread_id === 12)).toBe(true);
    });

    // And the sidebar, which the reconnect also left behind.
    expect(api.request).toHaveBeenCalledWith({ type: "get_inventory_snapshot" });
    resyncOpenChats();
  });

  it("re-reads the open chats when the window regains focus", async () => {
    answerEverything();
    const { startStore, threadsStore } = await import("./index");
    const { chatStore } = await import("./chat");
    await startStore();
    threadsStore.setMany({ alpha: [thread(21)] });
    chatStore.slice(21);
    const before = chatPulls(api.request.mock.calls).length;

    const onFocus = api.onWindowFocus.mock.calls[0]?.[0] as ((focused: boolean) => void) | undefined;
    expect(onFocus).toBeTypeOf("function");
    // Losing focus pulls nothing; regaining it is the catch-up moment.
    onFocus!(false);
    expect(chatPulls(api.request.mock.calls).length).toBe(before);

    onFocus!(true);
    await vi.waitFor(() => {
      expect(chatPulls(api.request.mock.calls).some((req) => req.thread_id === 21)).toBe(true);
    });
  });

  it("resyncs cached open tabs, including background chats, but not closed or unlisted slices", async () => {
    answerEverything();
    const { resyncOpenChats, threadsStore, nav } = await import("./index");
    const { chatStore } = await import("./chat");
    threadsStore.setMany({
      alpha: [thread(1), thread(3), thread(4, "closed")],
      beta: [thread(2)],
    });
    nav.selectWorkspace("alpha");
    nav.selectChatThread(1);
    for (const threadId of [1, 2, 4, 5, 6]) chatStore.slice(threadId);
    chatStore.setSession(6, { session_id: 60, status: "running", runtime_state: "idle", ready: true });

    resyncOpenChats();

    expect(chatPulls(api.request.mock.calls).map((req) => req.thread_id).sort()).toEqual([1, 2, 6]);
    await vi.waitFor(() => {
      expect(chatStore.slice(2).projection[0]?.body).toBe("updated-2");
    });
  });
});
