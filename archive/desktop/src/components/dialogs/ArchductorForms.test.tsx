// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "solid-js/web";

const send = vi.hoisted(() => vi.fn());
vi.mock("@/bridge/client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/bridge/client")>()),
  send,
}));

const { CreateArchductorForm } = await import("./ArchductorForms");
const { archductorsStore, nav, repositoriesStore, workspacesStore } = await import("@/store");

let dispose: (() => void) | undefined;
const done = vi.fn();

function mount() {
  const host = document.createElement("div");
  document.body.append(host);
  dispose = render(() => <CreateArchductorForm onDone={done} />, host);
  return host;
}

function type(el: HTMLInputElement | HTMLTextAreaElement, value: string) {
  el.value = value;
  el.dispatchEvent(new InputEvent("input", { bubbles: true }));
}

beforeEach(() => {
  send.mockReset();
  done.mockReset();
  repositoriesStore.setAll([{ name: "alpha" } as never]);
  workspacesStore.setAll([{ name: "berlin", repository: "alpha", status: "active" } as never]);
});

afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.innerHTML = "";
  archductorsStore.reset();
  repositoriesStore.setAll([]);
  workspacesStore.setAll([]);
  nav.goToDashboard();
});

describe("CreateArchductorForm", () => {
  it("creates with name, agent, first message and targets, then opens the new Archductor", async () => {
    send.mockImplementation(async (request: Record<string, unknown>) => ({
      type: "archductor",
      archductor: {
        id: 8,
        thread_id: 90,
        name: request.name,
        provider: request.provider,
        workspace: "@archductors",
        targets: [{ kind: "workspace", workspace: "berlin" }],
        watch_paused: false,
        directory: "/tmp/a/8",
        created_at: "1",
        updated_at: "1",
      },
    }));
    const host = mount();
    const create = () =>
      [...host.querySelectorAll<HTMLButtonElement>(".dialog-actions button")].find(
        (b) => b.textContent === "Create Archductor",
      )!;
    expect(create().disabled).toBe(true);

    type(host.querySelector<HTMLInputElement>(".dialog-field input")!, "Release Captain");
    // With no agent registry loaded, Claude and Codex are offered.
    const agents = [...host.querySelectorAll<HTMLButtonElement>(".arch-seg button")];
    expect(agents.map((b) => b.textContent)).toEqual(["Claude", "Codex"]);
    agents[0].click();
    type(host.querySelector<HTMLTextAreaElement>(".dialog-field textarea")!, "Keep the lanes moving.");

    // Choose… swaps in the picker; picking returns to the form with a chip.
    host.querySelector<HTMLButtonElement>(".arch-chip-add")!.click();
    host.querySelector<HTMLButtonElement>('[data-workspace="berlin"]')!.click();
    host.querySelector<HTMLButtonElement>(".arch-picker-foot .ui-button-primary")!.click();
    expect(host.querySelector(".arch-mini-targets .arch-chip-name")?.textContent).toBe("berlin");

    create().click();
    await vi.waitFor(() => expect(done).toHaveBeenCalled());
    expect(send).toHaveBeenCalledWith({
      type: "create_archductor",
      name: "Release Captain",
      provider: "claude",
      targets: [{ kind: "workspace", workspace: "berlin" }],
      message: "Keep the lanes moving.",
    });
    expect(nav.activePage()).toBe("archductor");
    expect(nav.selectedArchductor()).toBe(8);
  });

  it("keeps the dialog open and shows the daemon's error", async () => {
    send.mockResolvedValue({ type: "error", message: "an Archductor named Release Captain already exists" });
    const host = mount();
    type(host.querySelector<HTMLInputElement>(".dialog-field input")!, "Release Captain");
    [...host.querySelectorAll<HTMLButtonElement>(".dialog-actions button")]
      .find((b) => b.textContent === "Create Archductor")!
      .click();
    await vi.waitFor(() =>
      expect(host.querySelector(".dialog-error")?.textContent).toBe(
        "an Archductor named Release Captain already exists",
      ),
    );
    expect(done).not.toHaveBeenCalled();
  });
});
