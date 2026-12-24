// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "solid-js/web";
import type { Archductor } from "@/bridge/protocol";

const send = vi.hoisted(() => vi.fn());
vi.mock("@/bridge/client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/bridge/client")>()),
  send,
}));

// The chat components are the workspace chat's own and have their own tests;
// stubs here record what the page hands them.
vi.mock("./chat/Timeline", () => ({
  Timeline: (props: { threadId: number; workspace: string }) => (
    <div class="timeline-stub" data-thread={props.threadId} data-workspace={props.workspace} />
  ),
}));
vi.mock("./chat/Composer", () => ({
  Composer: (props: { threadId: number; workspace: string; provider: string; placeholder?: string }) => (
    <div
      class="composer-stub"
      data-thread={props.threadId}
      data-workspace={props.workspace}
      data-provider={props.provider}
      data-placeholder={props.placeholder}
    />
  ),
}));

const { ArchductorPage } = await import("./Archductor");
const { archductorsStore, dialogs, nav, workspacesStore, interactionsStore } = await import("@/store");

const CAPTAIN: Archductor = {
  id: 3,
  thread_id: 77,
  name: "Release Captain",
  provider: "claude",
  workspace: "@archductors",
  targets: [
    { kind: "workspace", workspace: "remote-listener" },
    { kind: "workspace", workspace: "ios-restyle" },
    { kind: "workspace", workspace: "auth-refresh" },
    { kind: "chat", workspace: "changes-count", thread_id: 12, title: "Count parity" },
  ],
  watch_paused: false,
  directory: "/tmp/archductors/3",
  created_at: "1766400000",
  updated_at: "1766400000",
};

function row(name: string, extra: Record<string, unknown>) {
  return { name, repository: "alpha", status: "active", activeSessions: 0, awaitingInput: false, ...extra } as never;
}

let dispose: (() => void) | undefined;
function mount() {
  const host = document.createElement("div");
  document.body.append(host);
  dispose = render(() => <ArchductorPage />, host);
  return host;
}

beforeEach(async () => {
  send.mockReset();
  send.mockImplementation(async (request: { type: string }) => {
    if (request.type === "list_archductors") return { type: "archductors", archductors: [CAPTAIN] };
    if (request.type === "list_chat_threads") return { type: "chat_threads", workspace: "@archductors", threads: [] };
    return { type: "error", message: `unmocked ${request.type}` };
  });
  await archductorsStore.refresh();
  workspacesStore.setAll([
    row("remote-listener", { awaitingInput: true }),
    row("ios-restyle", { activeSessions: 1 }),
    row("auth-refresh", {}),
  ]);
  nav.selectArchductor(CAPTAIN.id);
});

afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.innerHTML = "";
  archductorsStore.reset();
  workspacesStore.setAll([]);
  dialogs.close();
  nav.goToDashboard();
});

describe("ArchductorPage", () => {
  it("names the Archductor and its agent in the top bar", () => {
    const host = mount();
    expect(host.querySelector(".ws-topbar .arch-title-name")?.textContent).toBe("Release Captain");
    expect(host.querySelector(".ws-topbar .arch-kind")?.textContent).toBe("Archductor · Claude");
    const buttons = [...host.querySelectorAll(".ws-topbar-actions button")].map((b) => b.textContent?.trim());
    expect(buttons).toEqual(["Targets", "Pause updates", ""]);
  });

  it("shows one chip per target with the state the client actually knows", () => {
    const host = mount();
    const chips = [...host.querySelectorAll<HTMLElement>(".arch-strip .arch-chip:not(.arch-chip-add)")];
    expect(chips.map((chip) => chip.querySelector(".arch-chip-name")?.textContent)).toEqual([
      "remote-listener",
      "ios-restyle",
      "auth-refresh",
      "Count parity",
    ]);
    const state = (chip: HTMLElement) => chip.querySelector(".arch-chip-state")?.textContent ?? null;
    expect(state(chips[0])).toBe("needs input");
    expect(chips[0].querySelector(".arch-dot.warn")).not.toBeNull();
    expect(state(chips[1])).toBe("working");
    expect(chips[1].querySelector(".arch-dot.ok")).not.toBeNull();
    expect(state(chips[2])).toBe("idle");
    // Nothing is known about the chat, so nothing is invented.
    expect(state(chips[3])).toBeNull();
    expect(chips[3].querySelector(".arch-chip-scope")?.textContent).toBe("· changes-count");
    expect(host.querySelector(".arch-strip .arch-chip-add")?.textContent).toContain("Add");
  });

  it("shows a pending ask on a watched chat as needs input", () => {
    interactionsStore.request({
      id: "ask-1",
      provider_key: "claude",
      workspace: "changes-count",
      thread_id: 12,
      session_id: 1,
      kind: "user_question",
      title: "Keep it?",
      detail: "",
      questions: [],
      status: "pending",
    });
    const host = mount();
    const chat = host.querySelector<HTMLElement>('.arch-strip .arch-chip[data-target-kind="chat"]')!;
    expect(chat.querySelector(".arch-chip-state")?.textContent).toBe("needs input");
  });

  it("hands its thread in the hidden workspace to the timeline and composer", () => {
    const host = mount();
    const timeline = host.querySelector<HTMLElement>(".timeline-stub")!;
    expect(timeline.dataset.thread).toBe("77");
    expect(timeline.dataset.workspace).toBe("@archductors");
    const composer = host.querySelector<HTMLElement>(".composer-stub")!;
    expect(composer.dataset.thread).toBe("77");
    expect(composer.dataset.workspace).toBe("@archductors");
    expect(composer.dataset.provider).toBe("claude");
    expect(composer.dataset.placeholder).toBe("Message Release Captain…");
    // No workspace chrome: no chat tabs, no right rail.
    expect(host.querySelector(".ws-chat-tab-bar")).toBeNull();
    expect(host.querySelector(".ws-workbench-main")).toBeNull();
  });

  it("treats its chat as the one on screen", () => {
    mount();
    expect(nav.archductorThread()).toBe(77);
    expect(nav.chatThreadInView(77)).toBe(true);
    expect(nav.chatThreadInView(12)).toBe(false);
    dispose?.();
    dispose = undefined;
    expect(nav.archductorThread()).toBeNull();
  });

  it("opens the target picker from Targets and from + Add", () => {
    const host = mount();
    host.querySelector<HTMLButtonElement>(".ws-topbar-actions .arch-head-btn")!.click();
    expect(dialogs.current()).toEqual({ kind: "archductor-targets", id: 3 });
    dialogs.close();
    host.querySelector<HTMLButtonElement>(".arch-strip .arch-chip-add")!.click();
    expect(dialogs.current()).toEqual({ kind: "archductor-targets", id: 3 });
  });

  it("shows 'Updates paused' and offers Resume when paused", async () => {
    send.mockImplementation(async (request: { type: string }) => {
      if (request.type === "list_archductors") {
        return { type: "archductors", archductors: [{ ...CAPTAIN, watch_paused: true }] };
      }
      return { type: "chat_threads", workspace: "@archductors", threads: [] };
    });
    await archductorsStore.refresh();
    const host = mount();
    expect(host.querySelector(".arch-strip .arch-paused-pill")?.textContent).toBe("Updates paused");
    expect(host.textContent).toContain("Resume updates");
  });

  it("says so when the Archductor is gone", async () => {
    nav.selectArchductor(999);
    const host = mount();
    expect(host.querySelector(".empty-state")?.textContent).toBe("This Archductor no longer exists.");
  });
});
