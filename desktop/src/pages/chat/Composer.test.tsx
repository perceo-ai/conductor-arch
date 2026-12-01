import { createSignal } from "solid-js";
import { render } from "solid-js/web";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Composer } from "./Composer";

const send = vi.fn();
const pushToast = vi.fn();
const [session, setSession] = createSignal<{ session_id: number; runtime_state: string; ready: boolean } | null>(null);

vi.mock("@/bridge/client", () => ({ send: (...args: unknown[]) => send(...args) }));
vi.mock("@/store", () => ({
  chatStore: {
    slice: () => ({ session: session(), phase: { kind: "ready" }, messages: [], queue: [], planMode: false, approvalMode: false }),
  },
  interactionsStore: { pending: () => null },
  actions: {},
  prefsStore: { state: { keybindings: {} } },
  newChatContextStore: {},
  toastsStore: { push: (...args: unknown[]) => pushToast(...args), error: (...args: unknown[]) => pushToast(...args) },
}));
vi.mock("@/store/turnSound", () => ({ observeChatGeneration: vi.fn() }));
vi.mock("@/lib/workspaceFiles", () => ({ loadWorkspaceFiles: async () => [] }));
vi.mock("@/components/CompactSelect", () => ({ default: () => null }));
vi.mock("@/components/RichInput", () => ({ default: () => null }));
vi.mock("./composer/draftLifecycle", () => ({ createComposerDraftLifecycle: () => ({ initialNodes: [] }) }));

let host: HTMLDivElement;
let dispose: () => void;

function mount() {
  host = document.createElement("div");
  document.body.append(host);
  dispose = render(() => <Composer threadId={1} workspace="test" provider="claude" onChangeAgentModel={() => {}} />, host);
  const stop = host.querySelector<HTMLButtonElement>("button[aria-label='Stop session']");
  expect(stop).not.toBeNull();
  return stop!;
}

const killed = {
  type: "session_killed" as const,
  session_id: 7,
  pid: 4242,
  processes: 2,
  forced: false,
  survivors: [] as number[],
  already_exited: false,
};

beforeEach(() => {
  setSession(null);
  send.mockReset();
  send.mockResolvedValue({ type: "skills", skills: [] });
  pushToast.mockReset();
});

afterEach(() => {
  dispose?.();
  host?.remove();
});

describe("Composer stop session", () => {
  it("is disabled without a session and becomes available for an existing session", () => {
    const stop = mount();
    expect(stop.disabled).toBe(true);
    expect(stop.style.opacity).toBe("0.5");
    stop.click();
    expect(send).not.toHaveBeenCalledWith(expect.objectContaining({ type: "kill_session" }));
    setSession({ session_id: 7, runtime_state: "waiting_for_input", ready: true });
    expect(stop.disabled).toBe(false);
    expect(stop.style.opacity).toBe("");
  });

  it("prevents duplicate requests until the daemon confirms success", async () => {
    setSession({ session_id: 7, runtime_state: "running", ready: false });
    let resolveKill!: (value: typeof killed) => void;
    send.mockImplementation((request) => request.type === "kill_session"
      ? new Promise((resolve) => { resolveKill = resolve; })
      : Promise.resolve({ type: "skills", skills: [] }));
    const stop = mount();
    stop.click();
    stop.click();
    expect(stop.disabled).toBe(true);
    expect(send.mock.calls.filter(([request]) => request.type === "kill_session")).toEqual([[{ type: "kill_session", session_id: 7 }]]);
    expect(pushToast).not.toHaveBeenCalled();
    resolveKill(killed);
    await vi.waitFor(() => expect(pushToast).toHaveBeenCalledWith("Session 7 stopped.", "info"));
    expect(stop.disabled).toBe(false);
  });

  it.each([
    [{ ...killed, already_exited: true }, "Session 7 had already exited.", "info"],
    [{ ...killed, survivors: [99, 100] }, "Session 7 stopped, but processes from it are still running: pid 99, 100.", "error"],
    [{ type: "error", message: "unknown session" }, "Could not stop the session: unknown session", "error"],
    [{ type: "skills", skills: [] }, "Could not stop the session: unexpected response.", "error"],
  ])("reports the daemon outcome %#", async (response, message, kind) => {
    setSession({ session_id: 7, runtime_state: "waiting_for_input", ready: true });
    send.mockImplementation((request) => Promise.resolve(request.type === "kill_session" ? response : { type: "skills", skills: [] }));
    const stop = mount();
    stop.click();
    await vi.waitFor(() => {
      if (kind === "error") expect(pushToast).toHaveBeenCalledWith(message, kind, 0);
      else expect(pushToast).toHaveBeenCalledWith(message, kind);
    });
    expect(stop.disabled).toBe(false);
  });

  it("reports transport failures and permits retry", async () => {
    setSession({ session_id: 7, runtime_state: "waiting_for_input", ready: true });
    send.mockImplementation((request) => request.type === "kill_session"
      ? Promise.reject(new Error("connection lost"))
      : Promise.resolve({ type: "skills", skills: [] }));
    const stop = mount();
    stop.click();
    await vi.waitFor(() => expect(pushToast).toHaveBeenCalledWith("Could not stop the session: connection lost", "error", 0));
    expect(stop.disabled).toBe(false);
  });

  it("keeps Interrupt separate and does not report kill completion", async () => {
    setSession({ session_id: 7, runtime_state: "running", ready: false });
    mount();
    const interrupt = host.querySelector<HTMLButtonElement>("button[title='Interrupt']");
    expect(interrupt).not.toBeNull();
    interrupt!.click();
    await vi.waitFor(() => expect(send).toHaveBeenCalledWith({ type: "interrupt_turn", session_id: 7 }));
    expect(send).not.toHaveBeenCalledWith(expect.objectContaining({ type: "kill_session" }));
    expect(pushToast).not.toHaveBeenCalled();
  });
});
