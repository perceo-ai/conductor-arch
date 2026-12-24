import { Show } from "solid-js";
import type { Archductor, ArchductorTarget } from "@/bridge/protocol";
import { chatStore, interactionsStore, workspacesStore } from "@/store";
import { isGeneratingRuntimeState } from "@/lib/chatGeneration";
import { targetLabel } from "@/lib/archductorTargets";
import Icon from "./Icon";

// Target chips and the status reads behind them. Every state shown here comes
// from data the client already has — the workspace inventory, pending agent
// asks, and live session state — never a guess: a chat with nothing known
// about it shows no state at all.

export type TargetTone = "warn" | "ok" | "muted";

export interface TargetState {
  tone: TargetTone;
  label: string;
}

/** A watched workspace's state, from its sidebar row. */
export function workspaceTargetState(workspace: string): TargetState {
  const row = workspacesStore.row(workspace);
  if (!row) return { tone: "muted", label: "not open" };
  if (row.awaitingInput) return { tone: "warn", label: "needs input" };
  if (row.activeSessions > 0) return { tone: "ok", label: "working" };
  return { tone: "muted", label: "idle" };
}

/** A watched chat's state, only when something real is known about it. */
export function chatTargetState(threadId: number): TargetState | null {
  if (interactionsStore.pending(threadId) != null) return { tone: "warn", label: "needs input" };
  const session = chatStore.slice(threadId).session;
  if (session && isGeneratingRuntimeState(session.runtime_state ?? "")) return { tone: "ok", label: "working" };
  return null;
}

/** True when something the Archductor watches — or the Archductor itself — is waiting on a person. */
export function archductorNeedsInput(archductor: Archductor): boolean {
  if (interactionsStore.pending(archductor.thread_id) != null) return true;
  return archductor.targets.some((target) => {
    if (target.kind === "workspace" && target.workspace) {
      return workspacesStore.row(target.workspace)?.awaitingInput === true;
    }
    if (target.kind === "chat" && target.thread_id != null) {
      return interactionsStore.pending(target.thread_id) != null;
    }
    return false;
  });
}

/** True while the Archductor's own agent is mid-turn. */
export function archductorWorking(archductor: Archductor): boolean {
  const session = chatStore.slice(archductor.thread_id).session;
  return session != null && isGeneratingRuntimeState(session.runtime_state ?? "");
}

/** Every field a target kind might carry, for code that reads them generically. */
type LooseTarget = { kind: string; workspace?: string; thread_id?: number; title?: string | null };

export function TargetChip(props: { target: ArchductorTarget; withState?: boolean }) {
  const target = () => props.target as LooseTarget;
  const isChat = () => target().kind === "chat";
  const workspaceState = () => {
    const workspace = target().workspace;
    return props.withState && !isChat() && workspace ? workspaceTargetState(workspace) : null;
  };
  const chatState = () => {
    const threadId = target().thread_id;
    return props.withState && isChat() && threadId != null ? chatTargetState(threadId) : null;
  };
  const state = () => workspaceState() ?? chatState();
  return (
    <span
      class="arch-chip"
      data-target-kind={props.target.kind}
      title={isChat() ? "One chat" : "Workspace · all chats"}
    >
      <Show
        when={isChat()}
        fallback={
          <Show when={props.withState} fallback={<Icon name="git-branch" />}>
            <span class={`arch-dot ${workspaceState()?.tone ?? "muted"}`} />
          </Show>
        }
      >
        <Icon name="message-circle" />
      </Show>
      <span class="arch-chip-name">{targetLabel(props.target)}</span>
      <Show when={isChat() && target().workspace}>
        <span class="arch-chip-scope">· {target().workspace}</span>
      </Show>
      <Show when={state()}>{(known) => <span class="arch-chip-state">{known().label}</span>}</Show>
    </span>
  );
}
