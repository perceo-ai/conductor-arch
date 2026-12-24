import { describe, expect, it } from "vitest";
import {
  EMPTY_SELECTION,
  chatBox,
  filterPickerGroups,
  selectionFromTargets,
  selectionSummary,
  selectionToSpecs,
  selectionToTargets,
  targetLabel,
  toggleChat,
  toggleWorkspace,
  workspaceBox,
  workspaceHint,
  type PickerGroup,
} from "./archductorTargets";

const parity = { threadId: 11, workspace: "changes-count", title: "Count parity" };
const badge = { threadId: 12, workspace: "changes-count", title: "Badge follow-up" };

describe("target selection", () => {
  it("picking a workspace implies its chats and drops them as single picks", () => {
    let sel = toggleChat(EMPTY_SELECTION, parity);
    expect(workspaceBox(sel, "changes-count")).toBe("part");
    expect(chatBox(sel, "changes-count", 11)).toBe("on");
    expect(chatBox(sel, "changes-count", 12)).toBe("off");

    sel = toggleWorkspace(sel, "changes-count");
    expect(workspaceBox(sel, "changes-count")).toBe("on");
    expect(chatBox(sel, "changes-count", 11)).toBe("implied");
    expect(chatBox(sel, "changes-count", 12)).toBe("implied");
    expect(sel.chats).toEqual([]);
  });

  it("an implied chat does not toggle on its own", () => {
    const sel = toggleWorkspace(EMPTY_SELECTION, "changes-count");
    expect(toggleChat(sel, badge)).toBe(sel);
  });

  it("unpicking the workspace leaves nothing picked under it", () => {
    const sel = toggleWorkspace(toggleWorkspace(EMPTY_SELECTION, "berlin"), "berlin");
    expect(workspaceBox(sel, "berlin")).toBe("off");
    expect(sel).toEqual(EMPTY_SELECTION);
  });

  it("toggles a single chat off again", () => {
    const sel = toggleChat(toggleChat(EMPTY_SELECTION, parity), parity);
    expect(sel.chats).toEqual([]);
    expect(workspaceBox(sel, "changes-count")).toBe("off");
  });

  it("hints 'all chats · N' or 'k of N chats'", () => {
    const sel = toggleChat(EMPTY_SELECTION, parity);
    expect(workspaceHint(sel, "changes-count", 2)).toBe("1 of 2 chats");
    expect(workspaceHint(sel, "remote-listener", 1)).toBe("all chats · 1");
    expect(workspaceHint(toggleWorkspace(sel, "remote-listener"), "remote-listener", 1)).toBe("all chats · 1");
  });

  it("summarises like the mockup: '2 workspaces · 1 chat'", () => {
    let sel = toggleWorkspace(EMPTY_SELECTION, "remote-listener");
    sel = toggleWorkspace(sel, "ios-restyle");
    sel = toggleChat(sel, parity);
    expect(selectionSummary(sel)).toBe("2 workspaces · 1 chat");
    expect(selectionSummary(toggleWorkspace(EMPTY_SELECTION, "a"))).toBe("1 workspace · 0 chats");
    expect(selectionSummary(EMPTY_SELECTION)).toBe("Nothing selected");
  });

  it("converts to the daemon's specs: workspaces by name, chats by id alone", () => {
    let sel = toggleWorkspace(EMPTY_SELECTION, "remote-listener");
    sel = toggleChat(sel, parity);
    expect(selectionToSpecs(sel)).toEqual([
      { kind: "workspace", workspace: "remote-listener" },
      { kind: "chat", thread_id: 11 },
    ]);
    expect(selectionToTargets(sel)).toEqual([
      { kind: "workspace", workspace: "remote-listener" },
      { kind: "chat", workspace: "changes-count", thread_id: 11, title: "Count parity" },
    ]);
  });

  it("reads an Archductor's targets back, skipping unknown kinds and covered chats", () => {
    const sel = selectionFromTargets([
      { kind: "workspace", workspace: "berlin" },
      { kind: "chat", workspace: "berlin", thread_id: 3, title: "covered" },
      { kind: "chat", workspace: "changes-count", thread_id: 11, title: "Count parity" },
      { kind: "repository", workspace: "whatever" },
    ]);
    expect(sel.workspaces).toEqual(["berlin"]);
    expect(sel.chats).toEqual([parity]);
  });
});

describe("filterPickerGroups", () => {
  const groups: PickerGroup[] = [
    {
      repository: "conductor-arch",
      workspaces: [
        { name: "remote-listener", chats: [{ threadId: 1, title: "Fix listener drop" }] },
        {
          name: "changes-count",
          chats: [
            { threadId: 11, title: "Count parity" },
            { threadId: 12, title: "Badge follow-up" },
          ],
        },
      ],
    },
    { repository: "perceo-web", workspaces: [{ name: "pricing-page", chats: [] }] },
  ];

  it("returns everything for an empty query", () => {
    expect(filterPickerGroups(groups, "  ")).toEqual(groups);
  });

  it("keeps a matching workspace whole, and a workspace only for its matching chats", () => {
    expect(filterPickerGroups(groups, "listener")).toEqual([
      { repository: "conductor-arch", workspaces: [groups[0].workspaces[0]] },
    ]);
    expect(filterPickerGroups(groups, "badge")).toEqual([
      {
        repository: "conductor-arch",
        workspaces: [{ name: "changes-count", chats: [{ threadId: 12, title: "Badge follow-up" }] }],
      },
    ]);
    expect(filterPickerGroups(groups, "PERCEO")).toEqual([groups[1]]);
    expect(filterPickerGroups(groups, "nothing-like-this")).toEqual([]);
  });
});

describe("targetLabel", () => {
  it("names chats by title, falling back to their id", () => {
    expect(targetLabel({ kind: "workspace", workspace: "berlin" })).toBe("berlin");
    expect(targetLabel({ kind: "chat", workspace: "berlin", thread_id: 4, title: "Fix it" })).toBe("Fix it");
    expect(targetLabel({ kind: "chat", workspace: "berlin", thread_id: 4 })).toBe("#4");
  });
});
