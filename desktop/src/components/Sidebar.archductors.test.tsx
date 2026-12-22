// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "solid-js/web";

import type { Archductor } from "@/bridge/protocol";
import { archductorsStore, dialogs, nav, repositoriesStore, workspacesStore } from "@/store";
import type { RepositoryRow, WorkspaceRow } from "@/store";
import Sidebar from "./Sidebar";

const send = vi.hoisted(() => vi.fn());
vi.mock("@/bridge/client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/bridge/client")>()),
  send,
  repoAvatar: async () => ({ ok: false }),
}));

function repository(name: string, id: number): RepositoryRow {
  return {
    id,
    name,
    rootPath: `/tmp/${name}`,
    defaultBranch: "main",
    remoteName: "origin",
    activeWorkspaces: 0,
    totalWorkspaces: 0,
  };
}

function workspace(name: string, repo: string, id: number, extra: Partial<WorkspaceRow> = {}): WorkspaceRow {
  return {
    id,
    name,
    path: `/tmp/${repo}/${name}`,
    branch: name,
    baseRef: "main",
    status: "active",
    repository: repo,
    additions: 0,
    deletions: 0,
    openTodos: 0,
    openTasks: 0,
    blockedTasks: 0,
    activeSessions: 0,
    awaitingInput: false,
    runRunning: false,
    changedFiles: 0,
    updatedAt: "2026-11-06T00:00:00Z",
    ...extra,
  };
}

function archductor(id: number, name: string, extra: Partial<Archductor> = {}): Archductor {
  return {
    id,
    thread_id: 100 + id,
    name,
    provider: "claude",
    workspace: "@archductors",
    targets: [],
    watch_paused: false,
    directory: `/tmp/archductors/${id}`,
    created_at: "1766400000",
    updated_at: "1766400000",
    ...extra,
  };
}

async function seedArchductors(list: Archductor[]) {
  send.mockResolvedValueOnce({ type: "archductors", archductors: list });
  await archductorsStore.refresh();
}

let dispose: (() => void) | undefined;
function mount() {
  const host = document.createElement("div");
  document.body.append(host);
  dispose = render(() => <Sidebar collapsed={false} onToggle={() => {}} />, host);
  return host;
}

function typeFilter(value: string) {
  const input = document.querySelector<HTMLInputElement>("label.workspace-search input")!;
  input.value = value;
  input.dispatchEvent(new InputEvent("input", { bubbles: true }));
}

const archductorNames = () =>
  [...document.querySelectorAll(".arch-row .row-name")].map((el) => el.textContent);
const workspaceNames = () =>
  [...document.querySelectorAll(".workspace-list .workspace-row-shell .row-name")].map((el) =>
    el.getAttribute("title"),
  );

beforeEach(() => {
  send.mockReset();
  repositoriesStore.setAll([repository("alpha", 1)]);
  workspacesStore.setAll([
    workspace("remote-listener", "alpha", 1, { awaitingInput: true }),
    workspace("ios-restyle", "alpha", 2),
  ]);
});

afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.innerHTML = "";
  archductorsStore.reset();
  repositoriesStore.setAll([]);
  workspacesStore.setAll([]);
  dialogs.close();

});

describe("sidebar Archductors section", () => {
  it("orders nav, filter, Archductors, then Workspaces", async () => {
    await seedArchductors([archductor(1, "Release Captain")]);
    const host = mount();
    const order = [
      host.querySelector(".sidebar-nav-group"),
      host.querySelector("label.workspace-search"),
      host.querySelector(".projects-header.archductors-header"),
      host.querySelector(".arch-row"),
      host.querySelector(".projects-header.workspaces-header"),
      host.querySelector(".workspace-list"),
    ];
    for (const el of order) expect(el).not.toBeNull();
    for (let i = 1; i < order.length; i += 1) {
      // DOCUMENT_POSITION_FOLLOWING: the later element comes after the earlier.
      expect(order[i - 1]!.compareDocumentPosition(order[i]!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    }
    const headers = [...host.querySelectorAll(".projects-header .title")].map((el) => el.textContent);
    expect(headers).toEqual(["Archductors", "Workspaces"]);
    expect(host.querySelector<HTMLInputElement>("label.workspace-search input")!.placeholder).toBe("Filter");
  });

  it("shows an empty state when there are none", () => {
    const host = mount();
    expect(host.querySelector(".arch-empty")?.textContent).toBe("No Archductors yet");
    expect(host.querySelectorAll(".arch-row")).toHaveLength(0);
  });

  it("one filter narrows both the Archductors and the workspaces", async () => {
    await seedArchductors([archductor(1, "Release Captain"), archductor(2, "Night Shift")]);
    mount();
    expect(archductorNames()).toEqual(["Release Captain", "Night Shift"]);
    expect(workspaceNames()).toEqual(["remote-listener", "ios-restyle"]);

    typeFilter("night");
    expect(archductorNames()).toEqual(["Night Shift"]);
    expect(workspaceNames()).toEqual([]);

    typeFilter("restyle");
    expect(archductorNames()).toEqual([]);
    expect(workspaceNames()).toEqual(["ios-restyle"]);

    typeFilter("");
    expect(archductorNames()).toHaveLength(2);
    expect(workspaceNames()).toHaveLength(2);
  });

  it("shows the watch count, a dash when watching nothing, and the paused treatment", async () => {
    await seedArchductors([
      archductor(1, "Release Captain", {
        targets: [
          { kind: "workspace", workspace: "remote-listener" },
          { kind: "workspace", workspace: "ios-restyle" },
          { kind: "chat", workspace: "ios-restyle", thread_id: 7, title: "Count parity" },
        ],
      }),
      archductor(2, "Night Shift"),
      archductor(3, "Sleeper", { targets: [{ kind: "workspace", workspace: "ios-restyle" }], watch_paused: true }),
    ]);
    const host = mount();
    const rows = [...host.querySelectorAll<HTMLElement>(".arch-row")];
    expect(rows[0].querySelector(".arch-watch-count")?.textContent).toBe("3");
    expect(rows[0].querySelector(".arch-watch-count .ui-icon")).not.toBeNull();
    // remote-listener is waiting for input, and Release Captain watches it.
    expect(rows[0].querySelector(".workspace-row-awaiting")).not.toBeNull();
    expect(rows[1].querySelector(".arch-watch-count")?.textContent).toBe("—");
    expect(rows[1].classList.contains("arch-row-idle")).toBe(true);
    expect(rows[1].querySelector(".workspace-row-awaiting")).toBeNull();
    expect(rows[2].classList.contains("arch-row-paused")).toBe(true);
    expect(rows[2].querySelector(".arch-watch-count")?.textContent).toBe("paused");
  });

  it("opens the Archductor's page on click and marks the row selected", async () => {
    await seedArchductors([archductor(4, "Release Captain")]);
    const host = mount();
    const row = host.querySelector<HTMLButtonElement>(".arch-row")!;
    row.click();
    expect(nav.activePage()).toBe("archductor");
    expect(nav.selectedArchductor()).toBe(4);
    expect(row.classList.contains("selected")).toBe(true);
    nav.goToDashboard();
    expect(row.classList.contains("selected")).toBe(false);
  });

  it("opens the create dialog from the header's plus", () => {
    const host = mount();
    host.querySelector<HTMLButtonElement>('.archductors-header button[title="New Archductor"]')!.click();
    expect(dialogs.current()).toEqual({ kind: "create-archductor" });
  });
});
