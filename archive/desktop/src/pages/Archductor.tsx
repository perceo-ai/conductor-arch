import { For, Show, createEffect, createMemo, on, onCleanup } from "solid-js";
import type { Archductor } from "@/bridge/protocol";
import { archductorsStore, chatStore, interactionsStore, loadThread, nav, prefsStore, threadsStore, toastsStore } from "@/store";
import Icon from "@/components/Icon";
import { TargetChip } from "@/components/ArchductorChips";
import { openContextMenuAt } from "@/components/ContextMenu";
import {
  deleteArchductor,
  editArchductorTargets,
  renameArchductor,
  toggleArchductorPaused,
} from "@/components/archductorMenu";
import { agentLabel } from "@/components/dialogs/ArchductorForms";
import { seedForSelectedThread } from "@/lib/chatSeed";
import { Timeline } from "./chat/Timeline";
import { Composer } from "./chat/Composer";
import { InteractionBanner } from "./chat/Interactions";

// One Archductor's page: a manager chat that belongs to no workspace. A top
// bar like a workspace's, the strip of what it watches, then its one chat —
// no chat tabs, no diff/changes/checks/PR panels, no right rail. The chat is
// an ordinary thread in the hidden home workspace, so the timeline, the
// pinned ask and the composer are the workspace chat's own components.

function TopBar(props: { archductor: Archductor }) {
  let more: HTMLButtonElement | undefined;
  function openMore(event: MouseEvent) {
    event.preventDefault();
    event.stopPropagation();
    const rect = (more ?? (event.currentTarget as HTMLElement)).getBoundingClientRect();
    openContextMenuAt(rect.left, rect.bottom + 4, [
      { label: "Rename…", icon: "pencil", run: () => renameArchductor(props.archductor) },
      { label: "Delete…", destructive: true, run: () => deleteArchductor(props.archductor) },
    ]);
  }
  return (
    <div class="ws-topbar arch-topbar">
      <div class="ws-topbar-breadcrumb">
        <span class="arch-title">
          <span class="arch-glyph">
            <Icon name="radar" />
          </span>
          <span class="arch-title-name">{props.archductor.name}</span>
          <span class="arch-kind">Archductor · {agentLabel(props.archductor.provider)}</span>
        </span>
      </div>
      <div class="ws-topbar-actions">
        <button
          class="arch-head-btn ws-topbar-btn"
          title="Choose what it watches"
          onClick={() => editArchductorTargets(props.archductor)}
        >
          <Icon name="eye" />
          Targets
        </button>
        <button
          class="arch-head-btn ws-topbar-btn"
          title={
            props.archductor.watch_paused
              ? "Post watch updates into this chat again"
              : "Stop posting watch updates into this chat; you can still talk to it"
          }
          onClick={() => toggleArchductorPaused(props.archductor)}
        >
          <Icon name={props.archductor.watch_paused ? "play" : "square"} />
          {props.archductor.watch_paused ? "Resume updates" : "Pause updates"}
        </button>
        <button
          class="ui-button-icon ws-topbar-btn"
          title="More"
          aria-label="More"
          ref={more}
          onClick={openMore}
        >
          <Icon name="ellipsis" />
        </button>
      </div>
    </div>
  );
}

function MonitoringStrip(props: { archductor: Archductor }) {
  return (
    <div class="arch-strip">
      <span class="arch-strip-label">Watching</span>
      <Show
        when={props.archductor.targets.length > 0}
        fallback={<span class="arch-strip-empty">Nothing yet</span>}
      >
        <For each={props.archductor.targets}>{(target) => <TargetChip target={target} withState />}</For>
      </Show>
      <button
        type="button"
        class="arch-chip arch-chip-add"
        onClick={() => editArchductorTargets(props.archductor)}
      >
        <Icon name="plus" />
        Add
      </button>
      <Show when={props.archductor.watch_paused}>
        <span class="arch-paused-pill" title="Watch updates are paused">
          Updates paused
        </span>
      </Show>
    </div>
  );
}

function ArchductorIntro(props: { archductor: Archductor }) {
  return (
    <div class="new-chat-intro arch-intro">
      <div class="new-chat-title">{props.archductor.name}</div>
      <div class="new-chat-hint">
        An Archductor runs outside every workspace. Tell it what to keep an eye on; it posts what matters here
        and works through the archductor CLI and MCP.
      </div>
    </div>
  );
}

function ArchductorChat(props: { archductor: Archductor }) {
  const threadId = () => props.archductor.thread_id;
  // The hidden home workspace is not in the inventory, so its thread record
  // (model, effort) is read on its own. Failing that, the chat still works on
  // the provider's defaults.
  const thread = createMemo(() =>
    threadsStore.list(props.archductor.workspace).find((candidate) => candidate.id === threadId()),
  );
  createEffect(
    on(
      () => props.archductor.workspace,
      (workspace) => void threadsStore.refresh(workspace).catch(() => []),
    ),
  );

  // This page's chat counts as on screen: turn sounds and notifications treat
  // it like a focused chat.
  createEffect(
    on(threadId, (id) => {
      nav.setArchductorThread(id);
      loadThread(id);
    }),
  );
  onCleanup(() => nav.setArchductorThread(null));

  // A finished turn is acknowledged by being seen, as in a workspace chat.
  createEffect(() => {
    const id = threadId();
    if (!nav.windowFocused() || nav.activePage() !== "archductor") return;
    if (chatStore.slice(id).completedTurnAttention) chatStore.setCompletedTurnAttention(id, false);
  });

  // A chat with no recorded model is seeded with the default, as a new
  // workspace chat is; one with a model keeps its own.
  const seed = createMemo(() => {
    const record = thread();
    return record ? seedForSelectedThread(record, {}, prefsStore.seedModelFor) : undefined;
  });

  return (
    <div class="chat-surface arch-chat">
      <Timeline
        threadId={threadId()}
        workspace={props.archductor.workspace}
        intro={() => <ArchductorIntro archductor={props.archductor} />}
      />
      <Show when={interactionsStore.pending(threadId())}>
        {(rec) => (
          <Show when={rec().kind !== "plan_approval"}>
            <InteractionBanner rec={rec()} />
          </Show>
        )}
      </Show>
      <Composer
        threadId={threadId()}
        workspace={props.archductor.workspace}
        provider={props.archductor.provider}
        currentModel={thread()?.model}
        currentEffortMode={thread()?.effort_mode}
        currentFastMode={thread()?.fast_mode}
        seedModel={seed()}
        placeholder={`Message ${props.archductor.name}…`}
        onChangeAgentModel={(provider) => {
          if (provider !== props.archductor.provider) {
            toastsStore.push(
              `${props.archductor.name} runs on ${agentLabel(props.archductor.provider)}; create a new Archductor to use another agent.`,
            );
          }
        }}
      />
    </div>
  );
}

export function ArchductorPage() {
  const selectedId = () => archductorsStore.byId(nav.selectedArchductor())?.id;
  return (
    <div class="page-shell arch-page" data-focus-target="workspace-main" tabIndex={-1}>
      <Show
        when={selectedId()}
        keyed
        fallback={
          <div class="empty-state">
            {archductorsStore.loaded() ? "This Archductor no longer exists." : "Loading Archductor…"}
          </div>
        }
      >
        {/* Keyed on the id, not the record: every list refresh hands back a
            new object, and remounting the chat for that would drop scroll
            position and the composer's state. */}
        {(id) => (
          <Show when={archductorsStore.byId(id)}>
            {(found) => (
              <>
                <TopBar archductor={found()} />
                <MonitoringStrip archductor={found()} />
                <ArchductorChat archductor={found()} />
              </>
            )}
          </Show>
        )}
      </Show>
    </div>
  );
}
