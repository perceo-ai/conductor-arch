// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "solid-js/web";
import { repositoriesStore, threadsStore, workspacesStore } from "@/store";
import { EMPTY_SELECTION, type TargetSelection } from "@/lib/archductorTargets";
import { ArchductorTargetPicker } from "./ArchductorTargetPicker";

vi.mock("@/bridge/client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/bridge/client")>()),
  send: vi.fn(),
}));

function thread(id: number, title: string) {
  return { id, title, provider: "claude", status: "open", fast_mode: false, updated_at: "" };
}

let dispose: (() => void) | undefined;
let saved: TargetSelection | undefined;

function mount(initial: TargetSelection = EMPTY_SELECTION) {
  const host = document.createElement("div");
  document.body.append(host);
  dispose = render(
    () => (
      <ArchductorTargetPicker
        initial={initial}
        saveLabel="Save targets"
        onSave={(selection) => (saved = selection)}
        onCancel={() => {}}
      />
    ),
    host,
  );
  return host;
}

beforeEach(() => {
  saved = undefined;
  repositoriesStore.setAll([{ name: "conductor-arch" } as never, { name: "perceo-web" } as never]);
  workspacesStore.setAll([
    { name: "remote-listener", repository: "conductor-arch", status: "active" } as never,
    { name: "changes-count", repository: "conductor-arch", status: "active" } as never,
    { name: "old-thing", repository: "conductor-arch", status: "archived" } as never,
    { name: "pricing-page", repository: "perceo-web", status: "active" } as never,
  ]);
  threadsStore.setThreads("remote-listener", [thread(1, "Fix listener drop")]);
  threadsStore.setThreads("changes-count", [thread(11, "Count parity"), thread(12, "Badge follow-up")]);
});

afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.innerHTML = "";
  repositoriesStore.setAll([]);
  workspacesStore.setAll([]);
});

const pick = (host: HTMLElement, selector: string) => host.querySelector<HTMLButtonElement>(selector)!;

describe("ArchductorTargetPicker", () => {
  it("groups open workspaces by repository, with their chats beneath", () => {
    const host = mount();
    expect([...host.querySelectorAll(".arch-pick-repo")].map((el) => el.textContent)).toEqual([
      "conductor-arch",
      "perceo-web",
    ]);
    expect(host.querySelector('[data-workspace="old-thing"]')).toBeNull();
    expect(pick(host, '[data-workspace="changes-count"] .grow').textContent).toBe("Changes Count");
    expect(pick(host, '[data-workspace="changes-count"] .hint').textContent).toBe("all chats · 2");
    expect(host.querySelectorAll(".arch-pick.sub")).toHaveLength(3);
  });

  it("shows partial, implied and checked boxes as picks change, and saves the selection", () => {
    const host = mount();
    pick(host, '[data-thread-id="11"]').click();
    expect(pick(host, '[data-workspace="changes-count"] .arch-box').classList.contains("part")).toBe(true);
    expect(pick(host, '[data-workspace="changes-count"] .hint').textContent).toBe("1 of 2 chats");
    expect(host.querySelector(".arch-picker-foot .summary")?.textContent).toBe("0 workspaces · 1 chat");

    pick(host, '[data-workspace="remote-listener"]').click();
    expect(pick(host, '[data-thread-id="1"] .arch-box').classList.contains("implied")).toBe(true);
    // An implied chat cannot be unpicked on its own.
    pick(host, '[data-thread-id="1"]').click();
    expect(pick(host, '[data-thread-id="1"] .arch-box').classList.contains("implied")).toBe(true);
    expect(host.querySelector(".arch-picker-foot .summary")?.textContent).toBe("1 workspace · 1 chat");

    pick(host, ".arch-picker-foot .ui-button-primary").click();
    expect(saved).toEqual({
      workspaces: ["remote-listener"],
      chats: [{ threadId: 11, workspace: "changes-count", title: "Count parity" }],
    });
  });

  it("filters workspaces and chats", () => {
    const host = mount();
    const input = host.querySelector<HTMLInputElement>(".arch-picker-search input")!;
    input.value = "badge";
    input.dispatchEvent(new InputEvent("input", { bubbles: true }));
    expect([...host.querySelectorAll(".arch-pick .grow")].map((el) => el.textContent)).toEqual([
      "Changes Count",
      "Badge follow-up",
    ]);
  });
});
