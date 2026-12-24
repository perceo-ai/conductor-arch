import { createMemo, createResource, createSignal, For, Show } from "solid-js";
import {
  nav,
  archductorsStore,
  workspaceAwaitingAcknowledgement,
  workspacesStore,
  repositoriesStore,
  dialogs,
  actions,
  toastsStore,
  prefsStore,
  clientsStore,
  MissingLocalRepositoryError,
  LiveSourceSessionError,
} from "@/store";
import { repoAvatar, openExternal, selectFolder } from "@/bridge/client";
import { openContextMenu, openContextMenuFromKeyboard, type ContextMenuItem } from "./ContextMenu";
import ResizeHandle from "./ResizeHandle";
import { createPersistedWidth } from "@/lib/persistedWidth";
import { SIDEBAR_MAX, SIDEBAR_MIN, panelDragMax } from "@/lib/panelWidths";
import Icon from "./Icon";
import { workspaceRowActivity } from "@/lib/workspaceStatus";
import { workspaceDragProps } from "@/lib/workspaceDrag";
import {
  WORKSPACE_PR_STATE_ICON,
  WORKSPACE_PR_STATE_MOTION,
  deriveWorkspacePrAction,
  workspacePrActionInput,
} from "@/lib/workspacePrAction";
import { titleCaseWorkspace } from "@/lib/text";
import { fuzzyScore } from "@/lib/fuzzy";
import { sidebarWorkspaceNames, sidebarWorkspaceOrder } from "@/lib/sidebarWorkspaces";
import { runShellAction } from "@/lib/shellAction";
import ClientSwitcher from "./ClientSwitcher";
import PeekCard from "./PeekCard";
import { RepositoryPeek, WorkspacePeek } from "./SidebarPeek";
import type { Archductor } from "@/bridge/protocol";
import { archductorMenuItems } from "./archductorMenu";
import { archductorNeedsInput, archductorWorking } from "./ArchductorChips";
import {
  parseKeybindingOverrides,
  shortcutForAction,
  type ShortcutAction,
} from "@/lib/shortcuts";

// Run a lifecycle action and surface any failure as a toast rather than
// swallowing it — a silently-failing remove/delete is how a dead workspace ends
// up un-removable.
function runAction(label: string, p: Promise<unknown>): void {
  void p.catch((err) => toastsStore.error(`${label} failed: ${(err as Error).message}`));
}

/**
 * "Copy to this machine": take over a remote workspace with its latest chat.
 * A first copy on a machine with no clone of the repository asks where to put
 * one, then retries — the same flow as `remote import --clone-into`.
 */
async function copyWorkspaceToThisMachine(name: string): Promise<void> {
  const fromDaemon = clientsStore.selectedDaemon();
  let imported: { workspace: string };
  try {
    imported = await actions.importWorkspaceFromRemote({
      workspace: name,
      fromDaemon,
      threadId: "latest",
    });
  } catch (err) {
    if (!(err instanceof MissingLocalRepositoryError)) throw err;
    const parent = await selectFolder({
      title: `This machine has no clone of ${err.repositoryName}. Choose where to clone it`,
    });
    if (!parent) return;
    imported = await actions.importWorkspaceFromRemote({
      workspace: name,
      fromDaemon,
      threadId: "latest",
      cloneInto: `${parent.replace(/\/+$/, "")}/${err.repositoryName}`,
    });
  }
  toastsStore.push(`Copied ${name} to this machine as ${imported.workspace}`);
}

/**
 * "Transfer to <daemon>": move a workspace off the connected daemon, rather
 * than copying it. The source's agents are stopped, the target starts one and
 * picks the conversation up, and the source workspace is archived.
 *
 * A live agent on the source refuses the move; the user is asked before it is
 * stopped, because losing a turn mid-thought is their call and not ours.
 */
async function transferWorkspaceTo(name: string, target: TransferTarget): Promise<void> {
  // Both ends are captured here, once. A transfer runs for as long as the
  // agents take, and the source's calls must not follow the switcher if the
  // user changes daemons part-way through.
  const from = clientsStore.activeLabel();
  // The same call `activeLabel` and `isRemote` derive from, so the daemon the
  // transfer moves off is by construction the one on screen — including when
  // the environment pins it, which has no client id and is not this machine.
  const fromDaemon = clientsStore.selectedDaemon();
  const run = (force: boolean, cloneInto?: string) =>
    actions.transferWorkspace({
      workspace: name,
      toClientId: target.id,
      toLabel: target.label,
      fromLabel: from,
      fromDaemon,
      force,
      cloneInto,
    });
  const landed = async (force: boolean) => {
    let moved: { workspace: string };
    try {
      moved = await run(force);
    } catch (err) {
      if (!(err instanceof MissingLocalRepositoryError)) throw err;
      // The folder picker can only choose a path on *this* machine, so it is
      // only offered when this machine is the target. For a remote target,
      // say what to do there rather than picking a path it does not have.
      if (target.id !== null) {
        throw new Error(
          `${target.label} has no clone of ${err.repositoryName}; register one there first (archductor repo add), then transfer again`,
        );
      }
      const parent = await selectFolder({
        title: `This machine has no clone of ${err.repositoryName}. Choose where to clone it`,
      });
      if (!parent) return;
      moved = await run(force, `${parent.replace(/\/+$/, "")}/${err.repositoryName}`);
    }
    toastsStore.push(`Moved ${name} to ${target.label} as ${moved.workspace}`);
  };
  try {
    await landed(false);
  } catch (err) {
    if (!(err instanceof LiveSourceSessionError)) throw err;
    dialogs.open({
      kind: "confirm",
      title: `${name} has a running agent`,
      message: `${err.message} Stop it and move ${name} to ${target.label} anyway?`,
      confirmLabel: "Stop and move",
      onConfirm: () => runAction(`Transfer to ${target.label}`, landed(true)),
    });
  }
}

interface TransferTarget {
  /** Saved client id, or null for this machine. */
  id: string | null;
  label: string;
}

/** Every daemon this workspace could move to: the saved clients, minus the one
 * it is already on, plus this machine when the connection is to somewhere else. */
function transferTargets(): TransferTarget[] {
  const targets: TransferTarget[] = clientsStore.state.clients
    .filter((client) => client.id !== clientsStore.state.activeId)
    .map((client) => ({ id: client.id, label: client.label }));
  if (clientsStore.isRemote()) targets.unshift({ id: null, label: "this machine" });
  return targets;
}

// Right-click actions for a workspace — Rename / Duplicate / Archive|Restore /
// Delete plus Open and a "More…" escape hatch to the full actions dialog (branch
// ops, link dir, default provider). Shared by the sidebar, History, and the
// dashboard: archived workspaces are not in the sidebar, so History and the
// dashboard are where Restore and Delete reach them. Uses in-app dialogs rather
// than window.prompt/confirm, which are unreliable in the Electron renderer
// (that's why "Remove" appeared to do nothing).
function branchLabel(name: string): string {
  return workspacesStore.row(name)?.branch || "its branch";
}

export function workspaceMenuItems(name: string): ContextMenuItem[] {
  const archived = () => workspacesStore.row(name)?.status === "archived";
  return [
    { label: "Open", run: () => nav.selectWorkspace(name) },
    { label: "Open in Split Right", icon: "panel-right", run: () => nav.openWorkspaceInSplit(name, "right") },
    { label: "Open in Split Down", run: () => nav.openWorkspaceInSplit(name, "down") },
    ...(nav.workspacePanes().panes.some((pane) => pane.workspace === name)
      ? [{ label: "Close", icon: "x" as const, run: () => nav.closeWorkspacePane(name) }]
      : []),
    // Only across a machine boundary: "copy to this machine" is meaningless
    // when this machine is already the one running it.
    ...(clientsStore.isRemote()
      ? [
          {
            label: "Copy to this machine",
            icon: "arrow-down-circle" as const,
            run: () => runAction("Copy to this machine", copyWorkspaceToThisMachine(name)),
          },
        ]
      : []),
    // One item per candidate daemon rather than a submenu: the context menu is
    // flat, and "Transfer to <name>" reads as the picker it is.
    ...transferTargets().map((target) => ({
      label: `Transfer to ${target.label}…`,
      icon: "arrow-right-circle" as const,
      run: () =>
        runAction(`Transfer to ${target.label}`, transferWorkspaceTo(name, target)),
    })),
    {
      label: prefsStore.isPinned(name) ? "Unpin" : "Pin to top",
      run: () => prefsStore.togglePinned(name),
    },
    {
      label: "Rename…",
      run: () =>
        dialogs.open({
          kind: "confirm",
          title: `Rename ${name}`,
          message: "Give the workspace a new name.",
          confirmLabel: "Rename",
          input: { label: "New name", initialValue: name },
          onConfirm: (v) => {
            if (v && v !== name) runAction("Rename", actions.renameWorkspace(name, v));
          },
        }),
    },
    {
      label: "Duplicate…",
      run: () =>
        dialogs.open({
          kind: "confirm",
          title: `Duplicate ${name}`,
          message: "Create a copy of this workspace under a new name.",
          confirmLabel: "Duplicate",
          input: { label: "New name", initialValue: `${name}-copy` },
          onConfirm: (v) => {
            if (v) runAction("Duplicate", actions.duplicateWorkspace(name, v));
          },
        }),
    },
    archived()
      ? { label: "Restore", run: () => runAction("Restore", actions.restoreWorkspace(name)) }
      : {
          label: "Archive",
          run: () =>
            dialogs.open({
              kind: "confirm",
              title: `Archive ${name}`,
              message: `Archive "${name}"? It leaves the sidebar, but its worktree, branch, and chats stay on disk. Restore it from History.`,
              confirmLabel: "Archive",
              onConfirm: () => runAction("Archive", actions.archiveWorkspace(name)),
            }),
        },
    {
      label: "Delete",
      destructive: true,
      run: () =>
        dialogs.open({
          kind: "confirm",
          title: `Delete ${name}`,
          message: `Delete "${name}"? Removes its worktree from disk, uncommitted changes included, and deletes the local branch ${branchLabel(name)}. Anything pushed to the remote is kept.`,
          confirmLabel: "Delete",
          destructive: true,
          onConfirm: () => runAction("Delete", actions.deleteWorkspace(name)),
        }),
    },
    { label: "More actions…", run: () => dialogs.open({ kind: "workspace-actions", workspace: name }) },
  ];
}

// Right-click actions for a project (repository) row.
function repoMenuItems(repo: string): ContextMenuItem[] {
  return [
    {
      label: "New workspace",
      run: () => dialogs.open({ kind: "create-workspace", repository: repo }),
    },
    {
      label: "Open in editor",
      run: () => {
        const root = repositoriesStore.row(repo)?.rootPath;
        if (root) runShellAction("Open in editor", openExternal(root));
      },
    },
    {
      label: "Remove project",
      destructive: true,
      run: () =>
        dialogs.open({
          kind: "confirm",
          title: `Remove ${repo}`,
          message: `Remove project "${repo}"? Drops it (and its workspace records) from Archductor. Local files are left alone.`,
          confirmLabel: "Remove project",
          destructive: true,
          onConfirm: () => runAction("Remove project", actions.removeRepository(repo)),
        }),
    },
  ];
}


// Left sidebar: nav group (Dashboard/History) + workspace list. Repositories are
// the top-level rows; each repo's workspaces are nested beneath it so a repo
// with no workspaces yet still appears. Each workspace row reads only its own
// store slice, so a status change on one workspace re-renders that row alone.

function keyHint(action: ShortcutAction): string | undefined {
  return shortcutForAction(action, parseKeybindingOverrides(prefsStore.state.keybindings));
}

/** "Settings", plus its shortcut when one is bound — the tooltip now carries
 * what the button's label used to say. */
function settingsTitle(): string {
  const hint = keyHint("goto-settings");
  return hint ? `Settings (${hint})` : "Settings";
}

/** Each of the first nine workspaces' numbered slot: `order[i]` holds
 * `switch-workspace-${i + 1}`, the pairing App.tsx resolves with `names[N - 1]`.
 * A repeated name keeps its first slot, as `indexOf` would. */
export function workspaceSlotMap(order: readonly string[]): Map<string, ShortcutAction> {
  const slots = new Map<string, ShortcutAction>();
  for (const [index, name] of order.slice(0, 9).entries()) {
    if (!slots.has(name)) slots.set(name, `switch-workspace-${index + 1}` as ShortcutAction);
  }
  return slots;
}

// Module-level so every row shares one walk of the sidebar order, recomputed
// when something that order reads changes rather than once per row.
const workspaceSlots = createMemo(() =>
  workspaceSlotMap(
    sidebarWorkspaceOrder(
      repositoriesStore.state.order,
      workspacesStore.state.order,
      (candidate) => workspacesStore.row(candidate),
      (candidate) => prefsStore.isPinned(candidate),
    ),
  ),
);

/** The row's numbered slot, counted down the rendered list — the same order
 * `switch-workspace-N` resolves through in App.tsx. */
function workspaceShortcut(name: string): ShortcutAction | undefined {
  return workspaceSlots().get(name);
}

function WorkspaceRow(props: { name: string }) {
  const row = () => workspacesStore.row(props.name);
  // The Archductor page is not this workspace's, even with it still selected underneath.
  const selected = () => nav.selectedWorkspace() === props.name && nav.activePage() !== "archductor";
  const gitState = () => deriveWorkspacePrAction(workspacePrActionInput(row(), undefined));
  const hasDiffStats = () => ((row()?.additions ?? 0) > 0 || (row()?.deletions ?? 0) > 0);
  const activity = () => workspaceRowActivity(row() ?? {});
  const awaitingAcknowledgement = () => workspaceAwaitingAcknowledgement(props.name);
  const shortcutHint = () => {
    const shortcut = workspaceShortcut(props.name);
    return shortcut ? keyHint(shortcut) : undefined;
  };
  return (
    <PeekCard
      content={<Show when={row()}>{(details) => <WorkspacePeek row={details()} />}</Show>}
    >
      {(peek) => (
        <button
          {...peek}
          class="workspace-row-shell"
          classList={{ selected: selected() }}
          {...workspaceDragProps(() => props.name)}
          data-shortcut={shortcutHint()}
          onClick={() => nav.selectWorkspace(props.name)}
          onContextMenu={(e) => openContextMenu(e, workspaceMenuItems(props.name))}
          onKeyDown={(e) => {
            if (typeof peek.onKeyDown === "function") peek.onKeyDown(e);
            if (e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")) {
              openContextMenuFromKeyboard(e, workspaceMenuItems(props.name));
            }
          }}
        >
          <span class="workspace-row-head">
        {/* Icon keys off `state`, not `action`: six situations share the
            `view` action and used to share one glyph, which made a merged PR
            indistinguishable from failing checks at a glance. */}
        {/* A finished chat nobody has read outranks the git state until it is
            seen; the state is one click away, the reply is what is waiting. */}
        <Show
          when={!awaitingAcknowledgement()}
          fallback={
            <span class="workspace-git-state workspace-turn-unread" title="A chat finished and is waiting to be read">
              <span class="workspace-row-live-dot" />
            </span>
          }
        >
          <span
            class={`workspace-git-state workspace-git-state-${gitState().state}`}
            classList={{
              [`workspace-git-state-motion-${WORKSPACE_PR_STATE_MOTION[gitState().state]}`]:
                WORKSPACE_PR_STATE_MOTION[gitState().state] != null,
            }}
            title={gitState().detail ? `${gitState().title} · ${gitState().detail}` : gitState().title}
          >
            <Icon name={WORKSPACE_PR_STATE_ICON[gitState().state]} />
          </span>
        </Show>
        <span class="row-name" title={props.name}>{titleCaseWorkspace(props.name)}</span>
        {/* A blocked agent is otherwise indistinguishable from a working one
            in this list, which is how a session sits parked for minutes. */}
        <Show when={prefsStore.isPinned(props.name)}>
          <span class="workspace-row-indicator workspace-row-pinned" title="Pinned">
            <Icon name="arrow-up" />
          </span>
        </Show>
        <Show when={row()?.awaitingInput}>
          <span
            class="workspace-row-indicator workspace-row-awaiting"
            title="An agent is waiting for your answer"
          >
            <Icon name="alert" />
          </span>
        </Show>
        {/* One indicator for "something is live here", not a row of unlabelled
            glyphs. A PR badge used to sit here too, duplicating the PR-state
            icon at the start of the row. */}
        <Show when={activity()}>
          {(live) => (
            <span class="workspace-row-live" title={live().title}>
              <span class="workspace-row-live-dot" />
              <Show when={live().count > 1}>
                <span class="workspace-row-live-count">{live().count}</span>
              </Show>
            </span>
          )}
        </Show>
        <Show when={hasDiffStats()}>
          <span class="workspace-row-diff">
            <span class="workspace-row-additions">+{row()?.additions ?? 0}</span>
            <span class="workspace-row-deletions">-{row()?.deletions ?? 0}</span>
          </span>
        </Show>
          </span>
        </button>
      )}
    </PeekCard>
  );
}

// Same owner avatar as the add-project picker, resolved from the repo's git
// remote. Falls back to a monogram glyph while loading or for non-GitHub repos.
function ProjectAvatar(props: { repo: string }) {
  const row = () => repositoriesStore.row(props.repo);
  const [broken, setBroken] = createSignal(false);
  const [avatar] = createResource(
    () => row(),
    async (r) => {
      const res = await repoAvatar({ rootPath: r.rootPath, remoteName: r.remoteName });
      return res.ok ? res.avatarUrl : "";
    },
  );
  return (
    <Show
      when={avatar() && !broken()}
      fallback={<span class="project-avatar project-avatar-fallback">{props.repo[0]?.toUpperCase() ?? "?"}</span>}
    >
      <img class="project-avatar" src={avatar()} alt="" loading="lazy" onError={() => setBroken(true)} />
    </Show>
  );
}

// Sidebar filter. Module-level so the project groups, the Archductor rows and
// the input share it without threading a prop through every row. One box
// filters both lists.
const [workspaceFilter, setWorkspaceFilter] = createSignal("");

/** Match on the workspace name and its branch — people search for either. */
function matchesFilter(name: string, query: string): boolean {
  const trimmed = query.trim();
  if (!trimmed) return true;
  const row = workspacesStore.row(name);
  return (
    fuzzyScore(trimmed, name) !== null ||
    (row?.branch ? fuzzyScore(trimmed, row.branch) !== null : false)
  );
}

/** Archductors match the sidebar filter on their name. */
function archductorMatchesFilter(archductor: Archductor, query: string): boolean {
  const trimmed = query.trim();
  return !trimmed || fuzzyScore(trimmed, archductor.name) !== null;
}

function ArchductorRow(props: { archductor: Archductor }) {
  const selected = () =>
    nav.activePage() === "archductor" && nav.selectedArchductor() === props.archductor.id;
  const watching = () => props.archductor.targets.length;
  const paused = () => props.archductor.watch_paused;
  const items = () => archductorMenuItems(props.archductor);
  return (
    <button
      class="workspace-row-shell arch-row"
      classList={{
        selected: selected(),
        "arch-row-idle": watching() === 0,
        "arch-row-paused": paused(),
      }}
      data-archductor-id={props.archductor.id}
      onClick={() => nav.selectArchductor(props.archductor.id)}
      onContextMenu={(e) => openContextMenu(e, items())}
      onKeyDown={(e) => {
        if (e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")) {
          openContextMenuFromKeyboard(e, items());
        }
      }}
    >
      <span class="workspace-row-head">
        <span class="arch-glyph">
          <Icon name="radar" />
        </span>
        <span class="row-name" title={props.archductor.name}>
          {props.archductor.name}
        </span>
        <Show when={archductorNeedsInput(props.archductor)}>
          <span
            class="workspace-row-indicator workspace-row-awaiting"
            title="A monitored chat needs you"
          >
            <Icon name="alert" />
          </span>
        </Show>
        <Show when={archductorWorking(props.archductor)}>
          <span class="workspace-row-live" title="Working">
            <span class="workspace-row-live-dot" />
          </span>
        </Show>
        <Show
          when={!paused()}
          fallback={
            <span class="arch-watch-count arch-watch-paused" title="Watch updates paused">
              paused
            </span>
          }
        >
          <Show
            when={watching() > 0}
            fallback={
              <span class="arch-watch-count" title="Not watching anything">
                —
              </span>
            }
          >
            <span class="arch-watch-count" title={`Watching ${watching()}`}>
              <Icon name="eye" />
              {watching()}
            </span>
          </Show>
        </Show>
      </span>
    </button>
  );
}

function ArchductorSection() {
  const shown = createMemo(() =>
    archductorsStore.list().filter((archductor) => archductorMatchesFilter(archductor, workspaceFilter())),
  );
  return (
    <div class="arch-section">
      <Show
        when={archductorsStore.list().length > 0}
        fallback={<div class="arch-empty">No Archductors yet</div>}
      >
        <For each={shown()}>{(archductor) => <ArchductorRow archductor={archductor} />}</For>
      </Show>
    </div>
  );
}

function ProjectGroup(props: { repo: string }) {
  const names = () =>
    sidebarWorkspaceNames(
      workspacesStore.state.order,
      (name) => workspacesStore.row(name),
      props.repo,
      (name) => matchesFilter(name, workspaceFilter()),
      (name) => prefsStore.isPinned(name),
    );
  return (
    <div class="project-group">
      <PeekCard
        content={
          <Show when={repositoriesStore.row(props.repo)}>
            {(row) => <RepositoryPeek row={row()} />}
          </Show>
        }
      >
        {(peek) => (
          <div
            {...peek}
            class="project-row"
            tabIndex={0}
            onContextMenu={(e) => openContextMenu(e, repoMenuItems(props.repo))}
            onKeyDown={(e) => {
              if (typeof peek.onKeyDown === "function") peek.onKeyDown(e);
              if (e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")) {
                openContextMenuFromKeyboard(e, repoMenuItems(props.repo));
              }
            }}
          >
            <ProjectAvatar repo={props.repo} />
            <span class="project-name">{props.repo}</span>
            <button
              class="ui-button-icon project-add"
              title="New workspace"
              data-shortcut={keyHint("new-workspace")}
              onClick={() => dialogs.open({ kind: "create-workspace", repository: props.repo })}
            >
              <Icon name="plus" />
            </button>
          </div>
        )}
      </PeekCard>
      <For each={names()}>{(name) => <WorkspaceRow name={name} />}</For>
    </div>
  );
}

export default function Sidebar(props: { collapsed: boolean; onToggle: () => void }) {
  const [width, setWidth] = createPersistedWidth("sidebar.width", 280, SIDEBAR_MIN, SIDEBAR_MAX);
  return (
    <aside
      class="sidebar"
      data-focus-target="sidebar-search"
      tabIndex={-1}
      classList={{ collapsed: props.collapsed }}
      // flex-basis, not min-width: the column keeps its dragged width but can
      // still give ground (down to the CSS min) when the window gets narrow.
      style={props.collapsed ? undefined : { width: `${width()}px`, "flex-basis": `${width()}px` }}
    >
      <div class="sidebar-chrome drag-region">
        {/* Left third of this row is left clear for the window controls (see
            .window-controls, top-left). Back/forward + the sidebar toggle sit on
            the right, with the toggle to the right of the arrows. */}
        <div class="spacer" />
        <button
          class="ui-button-icon"
          disabled={!nav.canBack()}
          data-shortcut={keyHint("nav-back")}
          onClick={() => nav.back()}
          title="Back"
        >
          <Icon name="arrow-left" />
        </button>
        <button
          class="ui-button-icon"
          disabled={!nav.canForward()}
          data-shortcut={keyHint("nav-forward")}
          onClick={() => nav.forward()}
          title="Forward"
        >
          <Icon name="arrow-right" />
        </button>
        <button class="ui-button-icon" data-shortcut={keyHint("toggle-sidebar")} onClick={props.onToggle} title="Hide sidebar">
          <Icon name="panel-left" />
        </button>
      </div>

      <ClientSwitcher />

      <div class="sidebar-nav-group">
        <button
          class="sidebar-nav-button"
          classList={{ active: nav.activePage() === "dashboard" }}
          data-shortcut={keyHint("goto-dashboard")}
          onClick={() => nav.goToPage("dashboard")}
        >
          <Icon name="layout-dashboard" class="sidebar-nav-icon" />
          <span class="sidebar-nav-label">Dashboard</span>
        </button>
        <button
          class="sidebar-nav-button"
          classList={{ active: nav.activePage() === "attention" }}
          onClick={() => nav.goToAttention()}
        >
          <Icon name="alert-circle" class="sidebar-nav-icon" />
          <span class="sidebar-nav-label">Attention</span>
        </button>
        <button
          class="sidebar-nav-button"
          classList={{ active: nav.activePage() === "history" }}
          data-shortcut={keyHint("goto-history")}
          onClick={() => nav.goToPage("history")}
        >
          <Icon name="history" class="sidebar-nav-icon" />
          <span class="sidebar-nav-label">History</span>
        </button>
      </div>

      <label class="workspace-search">
        {/* Was a document glyph, which read as "file" rather than "search". */}
        <Icon name="search" class="workspace-search-icon" />
        <input
          value={workspaceFilter()}
          placeholder="Filter"
          aria-label="Filter Archductors and workspaces"
          onInput={(e) => setWorkspaceFilter(e.currentTarget.value)}
        />
        <Show when={workspaceFilter()}>
          <button
            class="ui-button-icon"
            title="Clear filter"
            onClick={() => setWorkspaceFilter("")}
          >
            <Icon name="x" />
          </button>
        </Show>
      </label>

      <div class="projects-header archductors-header">
        <span class="title">Archductors</span>
        <button
          class="ui-button-icon"
          title="New Archductor"
          onClick={() => dialogs.open({ kind: "create-archductor" })}
        >
          <Icon name="plus" />
        </button>
      </div>
      <ArchductorSection />

      <div class="projects-header workspaces-header">
        <span class="title">Workspaces</span>
        <button
            class="ui-button-icon"
            title="Add repository"
            data-shortcut={keyHint("add-project")}
            onClick={() => dialogs.open({ kind: "add-project" })}
          >
            <Icon name="plus" />
          </button>
      </div>


      <div class="workspace-list">
        <Show
          when={repositoriesStore.state.order.length > 0}
          fallback={<div class="empty-state">No repositories yet</div>}
        >
          <For each={repositoriesStore.state.order}>{(repo) => <ProjectGroup repo={repo} />}</For>
        </Show>
      </div>

      {/* Icon-only pair. What the Settings button used to say in a label now
          lives in `title`/`aria-label`, so the shortcut hint and the
          screen-reader name both survive losing the text. */}
      <div class="sidebar-footer">
        <button
          class="sidebar-footer-button"
          classList={{ active: nav.activePage() === "settings" }}
          data-shortcut={keyHint("goto-settings")}
          title={settingsTitle()}
          aria-label="Settings"
          onClick={() => nav.goToPage("settings")}
        >
          <Icon name="settings" class="sidebar-footer-icon" />
        </button>
        <button
          class="sidebar-footer-button"
          classList={{ active: nav.activePage() === "achievements" }}
          title="Achievements"
          aria-label="Achievements"
          onClick={() => nav.goToPage("achievements")}
        >
          <Icon name="trophy" class="sidebar-footer-icon" />
        </button>
      </div>

      <Show when={!props.collapsed}>
        <ResizeHandle
          edge="right"
          width={width}
          min={SIDEBAR_MIN}
          // There is no second fixed-width column left to measure: the region
          // model's right panel is gone and everything to the right of the
          // sidebar is one workbench that divides itself by ratio, each split
          // clamped in pixels against its children's minimums. So the only
          // reservation this drag owes is the workbench's own floor, which is
          // `panelDragMax`'s `centerMin` default. (It used to measure
          // `.ws-right-panel`, a selector nothing has emitted since the region
          // model was deleted — it always returned 0.)
          max={() =>
            panelDragMax({
              viewportWidth: window.innerWidth,
              hardMax: SIDEBAR_MAX,
              panelMin: SIDEBAR_MIN,
            })
          }
          onChange={setWidth}
        />
      </Show>
    </aside>
  );
}
