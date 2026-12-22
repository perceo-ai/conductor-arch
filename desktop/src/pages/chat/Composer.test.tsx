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
    // "never sends kill_session" clicks every button in the toolbar, so the
    // writers behind the other toggles have to exist.
    setPlanMode: vi.fn(),
    setApprovalMode: vi.fn(),
    setPhase: vi.fn(),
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
  return host;
}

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

describe("Composer toolbar", () => {
  // Stopping an agent's session process is not something the user manages:
  // the composer used to carry a "Stop session" control that called
  // `kill_session`, which exposed session lifecycle as a user-facing concept.
  it("offers no session control, for any session state", () => {
    const el = mount();
    const hasStop = () =>
      [...el.querySelectorAll("button")].some((b) =>
        /stop session|stopping/i.test(`${b.textContent} ${b.getAttribute("aria-label") ?? ""}`),
      );
    expect(hasStop()).toBe(false);
    setSession({ session_id: 7, runtime_state: "waiting_for_input", ready: true });
    expect(hasStop()).toBe(false);
    setSession({ session_id: 7, runtime_state: "running", ready: false });
    expect(hasStop()).toBe(false);
  });

  it("never sends kill_session", async () => {
    setSession({ session_id: 7, runtime_state: "running", ready: false });
    const el = mount();
    for (const button of el.querySelectorAll("button")) button.click();
    await Promise.resolve();
    expect(send).not.toHaveBeenCalledWith(expect.objectContaining({ type: "kill_session" }));
  });

  // The timeline's generation loader is the one place a running turn is
  // spelled out; the toolbar used to say it a second time.
  it("shows no generating or starting chip while a turn runs", () => {
    setSession({ session_id: 7, runtime_state: "running", ready: false });
    const el = mount();
    expect(el.textContent).not.toMatch(/generating|starting/i);
  });

  // What does remain: interrupting the running turn, in the send button's slot.
  it("keeps interrupting the running turn on the send control", async () => {
    setSession({ session_id: 7, runtime_state: "running", ready: false });
    const el = mount();
    const interrupt = el.querySelector<HTMLButtonElement>("button[title='Interrupt']");
    expect(interrupt).not.toBeNull();
    interrupt!.click();
    await vi.waitFor(() => expect(send).toHaveBeenCalledWith({ type: "interrupt_turn", session_id: 7 }));
    expect(send).not.toHaveBeenCalledWith(expect.objectContaining({ type: "kill_session" }));
  });
});
