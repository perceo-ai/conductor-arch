import type { ArchductorTarget, ArchductorTargetSpec } from "@/bridge/protocol";

// What an Archductor watches, as the target picker edits it. Pure: the picker
// component renders from these answers and the tests pin them down.
//
// The rule the picker shows: a workspace target covers all of its chats,
// including ones started later, so picking a workspace makes its chats
// "implied" (they are covered; they cannot be unpicked one by one). A
// workspace with only some chats picked is "partial".

export interface PickedChat {
  threadId: number;
  workspace: string;
  title?: string;
}

export interface TargetSelection {
  /** Whole-workspace targets, in the order they were picked. */
  workspaces: string[];
  /** Single-chat targets. Never one whose workspace is also picked. */
  chats: PickedChat[];
}

export type WorkspaceBox = "on" | "part" | "off";
export type ChatBox = "on" | "implied" | "off";

export const EMPTY_SELECTION: TargetSelection = { workspaces: [], chats: [] };

/** The selection an Archductor's current targets describe. Unknown kinds are skipped. */
export function selectionFromTargets(targets: readonly ArchductorTarget[]): TargetSelection {
  const workspaces: string[] = [];
  const chats: PickedChat[] = [];
  for (const target of targets) {
    if (target.kind === "workspace" && target.workspace) {
      if (!workspaces.includes(target.workspace)) workspaces.push(target.workspace);
    } else if (target.kind === "chat" && target.thread_id != null && target.workspace) {
      if (chats.some((chat) => chat.threadId === target.thread_id)) continue;
      chats.push({
        threadId: target.thread_id,
        workspace: target.workspace,
        title: target.title ?? undefined,
      });
    }
  }
  // A chat inside a picked workspace is already covered.
  return { workspaces, chats: chats.filter((chat) => !workspaces.includes(chat.workspace)) };
}

export function isWorkspacePicked(selection: TargetSelection, workspace: string): boolean {
  return selection.workspaces.includes(workspace);
}

/**
 * Pick or unpick a whole workspace. Picking it drops that workspace's single
 * chats — the workspace now covers them.
 */
export function toggleWorkspace(selection: TargetSelection, workspace: string): TargetSelection {
  if (isWorkspacePicked(selection, workspace)) {
    return { ...selection, workspaces: selection.workspaces.filter((name) => name !== workspace) };
  }
  return {
    workspaces: [...selection.workspaces, workspace],
    chats: selection.chats.filter((chat) => chat.workspace !== workspace),
  };
}

/**
 * Pick or unpick one chat. A chat inside a picked workspace is implied and
 * does not toggle on its own: unpick the workspace first.
 */
export function toggleChat(selection: TargetSelection, chat: PickedChat): TargetSelection {
  if (isWorkspacePicked(selection, chat.workspace)) return selection;
  if (selection.chats.some((picked) => picked.threadId === chat.threadId)) {
    return { ...selection, chats: selection.chats.filter((picked) => picked.threadId !== chat.threadId) };
  }
  return { ...selection, chats: [...selection.chats, chat] };
}

export function workspaceBox(selection: TargetSelection, workspace: string): WorkspaceBox {
  if (isWorkspacePicked(selection, workspace)) return "on";
  return selection.chats.some((chat) => chat.workspace === workspace) ? "part" : "off";
}

export function chatBox(selection: TargetSelection, workspace: string, threadId: number): ChatBox {
  if (isWorkspacePicked(selection, workspace)) return "implied";
  return selection.chats.some((chat) => chat.threadId === threadId) ? "on" : "off";
}

/** The right-hand hint on a workspace row: "all chats · 3", or "1 of 3 chats" when partial. */
export function workspaceHint(selection: TargetSelection, workspace: string, chatCount: number): string {
  if (workspaceBox(selection, workspace) === "part") {
    const picked = selection.chats.filter((chat) => chat.workspace === workspace).length;
    return `${picked} of ${chatCount} ${chatCount === 1 ? "chat" : "chats"}`;
  }
  return `all chats · ${chatCount}`;
}

function plural(count: number, one: string, many: string): string {
  return `${count} ${count === 1 ? one : many}`;
}

/** Footer summary: "2 workspaces · 1 chat". */
export function selectionSummary(selection: TargetSelection): string {
  if (selection.workspaces.length === 0 && selection.chats.length === 0) return "Nothing selected";
  return `${plural(selection.workspaces.length, "workspace", "workspaces")} · ${plural(
    selection.chats.length,
    "chat",
    "chats",
  )}`;
}

/** What `create_archductor` / `set_archductor_targets` take. */
export function selectionToSpecs(selection: TargetSelection): ArchductorTargetSpec[] {
  return [
    ...selection.workspaces.map((workspace): ArchductorTargetSpec => ({ kind: "workspace", workspace })),
    ...selection.chats.map((chat): ArchductorTargetSpec => ({ kind: "chat", thread_id: chat.threadId })),
  ];
}

/** The same selection as display targets, for chips before anything is saved. */
export function selectionToTargets(selection: TargetSelection): ArchductorTarget[] {
  return [
    ...selection.workspaces.map((workspace): ArchductorTarget => ({ kind: "workspace", workspace })),
    ...selection.chats.map(
      (chat): ArchductorTarget => ({
        kind: "chat",
        workspace: chat.workspace,
        thread_id: chat.threadId,
        title: chat.title,
      }),
    ),
  ];
}

/** One workspace in the picker, with its open chats. */
export interface PickerWorkspace {
  name: string;
  chats: { threadId: number; title: string }[];
}

export interface PickerGroup {
  repository: string;
  workspaces: PickerWorkspace[];
}

/**
 * Narrow the picker to a query. A workspace that matches keeps all its chats;
 * otherwise it stays only for the chats that match. Case-insensitive substring
 * match on the workspace name and chat titles.
 */
export function filterPickerGroups(groups: readonly PickerGroup[], query: string): PickerGroup[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return groups.slice();
  const out: PickerGroup[] = [];
  for (const group of groups) {
    const repoMatches = group.repository.toLowerCase().includes(needle);
    const workspaces: PickerWorkspace[] = [];
    for (const workspace of group.workspaces) {
      if (repoMatches || workspace.name.toLowerCase().includes(needle)) {
        workspaces.push(workspace);
        continue;
      }
      const chats = workspace.chats.filter((chat) => chat.title.toLowerCase().includes(needle));
      if (chats.length > 0) workspaces.push({ ...workspace, chats });
    }
    if (workspaces.length > 0) out.push({ repository: group.repository, workspaces });
  }
  return out;
}

/** Short label for one target, for chips and the sidebar's tooltip. */
export function targetLabel(target: ArchductorTarget): string {
  if (target.kind === "chat") return target.title || `#${target.thread_id ?? "?"}`;
  return target.workspace ?? target.kind;
}
