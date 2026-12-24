import { Show, createEffect, createMemo, createResource, createSignal, on, onCleanup, onMount } from "solid-js";
import { send, openExternal } from "@/bridge/client";
import { nav, threadsStore, workspacesStore, toastsStore } from "@/store";
import type { ArchcarChatThread, ArchcarChecksSummary, WorkspaceGitAction } from "@/bridge/protocol";
import {
  WORKSPACE_PR_STATE_ICON,
  WORKSPACE_PR_STATE_MOTION,
  deriveWorkspacePrAction,
  shouldSyncPullRequest,
  workspacePrActionInput,
} from "@/lib/workspacePrAction";
import Icon from "@/components/Icon";
import { configuredShortcut } from "@/lib/configuredShortcut";
import type { ShortcutAction } from "@/lib/shortcuts";
import { providerToKind } from "./chat/providerKind";
import { refreshOnGitChange } from "@/store/gitRevision";

// Compact top-nav PR control. This keeps PR management present without making
// it a peer surface beside chat. Data comes from the workspace summary
// (PR number/state/url) plus get_checks_summary (check/run status,
// ahead/behind, conflicts).

// Last summary each workspace answered with. Two jobs: a workspace switch
// derives from its own stale checks instead of the previous workspace's (or
// none), and reads never go through the resource accessor — a plain read
// during the 10s poll re-registers with the panel's <Suspense>, detaching the
// whole bar until the poll resolves whenever a store update lands mid-fetch.
// That was the PR strip visibly blinking after agent turns.
const lastChecksByWorkspace = new Map<string, ArchcarChecksSummary>();

/** How often the summary is re-read while a check or run script is running. */
const CHECKS_BUSY_POLL_MS = 10_000;
/** How often otherwise: git changes arrive as events, this is a backstop. */
const CHECKS_IDLE_POLL_MS = 60_000;

export default function WorkspacePrBar(props: { workspace: string }) {
  const [busy, setBusy] = createSignal(false);
  const [checks, { refetch: refetchChecks }] = createResource(
    () => props.workspace,
    async (ws): Promise<ArchcarChecksSummary | undefined> => {
      try {
        const res = await send({ type: "get_checks_summary", workspace: ws });
        if (res.type !== "checks_summary") return lastChecksByWorkspace.get(ws);
        lastChecksByWorkspace.set(ws, res.summary);
        return res.summary;
      } catch {
        return lastChecksByWorkspace.get(ws);
      }
    },
  );
  // `checks.loading` and the map are read instead of `checks()` on purpose;
  // see `lastChecksByWorkspace`.
  const checksNow = () => (checks.loading ? lastChecksByWorkspace.get(props.workspace) : checks.latest);

  // Git changes arrive as events now (the daemon watches the worktree), so
  // the summary is re-read when one lands. It used to be re-read every 10s
  // regardless, and on a large repository one read costs more than a second
  // of git. What still has no event is a check or run script finishing, so
  // poll quickly only while one is running, slowly otherwise, and not at all
  // while the window is in the background.
  let lastChecksAt = Date.now();
  createEffect(on(() => checks.latest, () => (lastChecksAt = Date.now()), { defer: true }));
  refreshOnGitChange(
    () => props.workspace,
    () => Promise.resolve(refetchChecks()),
  );
  onMount(() => {
    const timer = window.setInterval(() => {
      if (!nav.windowFocused()) return;
      const now = checksNow();
      const busy = now?.check_status === "running" || now?.run_status === "running";
      if (busy || Date.now() - lastChecksAt >= CHECKS_IDLE_POLL_MS) void refetchChecks();
    }, CHECKS_BUSY_POLL_MS);
    onCleanup(() => window.clearInterval(timer));
  });

  const row = () => workspacesStore.row(props.workspace);
  const st = createMemo(() => deriveWorkspacePrAction(workspacePrActionInput(row(), checksNow())));

  // The stored PR otherwise only moves at agent turn boundaries, and CI
  // finishes (or is re-run) minutes after the turn that pushed. Re-read it from
  // GitHub once on arrival, then every minute, for as long as
  // `shouldSyncPullRequest` says there is something to learn. Keyed on the PR,
  // not the displayed state — "Behind base" outranks the checks on screen but
  // still needs them. The daemon broadcasts any change, which is what moves
  // the sidebar row too.
  let prSyncInFlight = false;
  async function syncPrChecks() {
    const ws = props.workspace;
    if (prSyncInFlight || !shouldSyncPullRequest(row())) return;
    prSyncInFlight = true;
    try {
      await send({ type: "refresh_pull_request", workspace: ws });
      if (ws === props.workspace) void refetchChecks();
    } catch {
      // No gh, no network: keep showing the last sync.
    } finally {
      prSyncInFlight = false;
    }
  }
  // Also the moment there is something new to learn: the PR itself appears (a
  // row with no PR number when the bar mounted gets one once the PR is
  // created), or a clean workspace gains changes and becomes worth asking
  // GitHub about, since a PR may have been opened outside the app. Keyed on
  // eligibility, not the diff counts, so ordinary edits do not re-fire it.
  // A memoized string, because `on` alone re-runs on every row update even
  // when the values it returns are unchanged.
  const prSyncKey = createMemo(
    () => `${props.workspace}|${row()?.prNumber ?? ""}|${shouldSyncPullRequest(row())}`,
  );
  createEffect(on(prSyncKey, () => void syncPrChecks()));
  onMount(() => {
    const timer = window.setInterval(() => void syncPrChecks(), 60_000);
    onCleanup(() => window.clearInterval(timer));
  });
  const actionShortcut = (): ShortcutAction | undefined => {
    if (st().action === "create") return "create-pr";
    if (st().action === "push") return "push-branch";
    if (st().action === "merge") return "merge-pr";
    if (st().action === "view") return "open-pr-github";
    return undefined;
  };

  function gitAction(): WorkspaceGitAction | null {
    const action = st().action;
    if (action === "create") return "create_pr";
    if (action === "push") return "push_branch";
    if (action === "merge") return "merge_pr";
    if (action === "view") return "open_pr";
    return null;
  }

  async function activeChatThread(): Promise<ArchcarChatThread> {
    const loaded = threadsStore.list(props.workspace);
    let threads = loaded.length > 0 ? loaded : await threadsStore.refresh(props.workspace);
    threads = threads.filter((thread) => thread.provider !== "shell");
    const selected = nav.threadFor(props.workspace);
    const existing = threads.find((thread) => thread.id === selected) ?? threads[0];
    if (existing) return existing;
    const created = await send({
      type: "create_chat_thread",
      workspace: props.workspace,
      provider: "codex",
      title: "Git control",
    });
    if (created.type !== "chat_thread_created") throw new Error("Unable to create chat thread.");
    // The answer carries the thread; no re-list needed to show its tab.
    threadsStore.addThread(props.workspace, created.thread);
    return created.thread;
  }

  async function queueAgentAction() {
    const action = gitAction();
    if (!action) return;
    const thread = await activeChatThread();
    const prompt = await send({
      type: "get_workspace_git_action_prompt",
      workspace: props.workspace,
      action,
      thread_id: thread.id,
    });
    if (prompt.type === "error") throw new Error(prompt.message);
    if (prompt.type !== "workspace_git_action_prompt") throw new Error("Unable to prepare agent prompt.");
    nav.selectThreadFor(props.workspace, thread.id);
    await send({
      type: "ensure_chat_thread_session",
      workspace: props.workspace,
      thread_id: thread.id,
      kind: providerToKind(thread.provider),
    });
    await send({
      type: "queue_chat_input",
      thread_id: thread.id,
      input: prompt.prompt,
      visible_input: prompt.visible_input,
      kind: "control_command",
      session_kind: providerToKind(thread.provider),
    });
    toastsStore.push(`${prompt.visible_input} queued in chat.`);
  }

  async function runAction() {
    const action = st().action;
    if (action === "none" || busy()) return;
    setBusy(true);
    try {
      await queueAgentAction();
    } catch (e) {
      toastsStore.error(`Action failed: ${String(e)}`);
    } finally {
      setBusy(false);
    }
  }

  return (
    <div class="ws-pr-bar" classList={{ [st().cssClass]: true }}>
      {/* Same glyph and colour the sidebar row shows for this workspace, so the
          two surfaces cannot describe the same PR differently. */}
      <span
        class={`workspace-git-state workspace-git-state-${st().state}`}
        classList={{
          [`workspace-git-state-motion-${WORKSPACE_PR_STATE_MOTION[st().state]}`]:
            WORKSPACE_PR_STATE_MOTION[st().state] != null,
        }}
        title={st().detail ? `${st().title} · ${st().detail}` : st().title}
      >
        <Icon name={WORKSPACE_PR_STATE_ICON[st().state]} />
      </span>
      <Show when={row()?.prNumber}>
        <button
          class="ws-pr-chip"
          title="Open pull request"
          data-shortcut={configuredShortcut("open-pr-github")}
          onClick={() => {
            const url = row()?.prUrl;
            if (url) void openExternal(url);
          }}
        >
          #{row()!.prNumber}
        </button>
      </Show>
      <span class="ws-pr-status-title">{st().title}</span>
      <Show when={st().detail}>
        <span class="ws-pr-status-detail" title={st().detail}>{st().detail}</span>
      </Show>
      <button
        class="ws-pr-action-button"
        disabled={st().action === "none" || busy()}
        data-shortcut={actionShortcut() ? configuredShortcut(actionShortcut()!) : undefined}
        onClick={() => void runAction()}
      >
        {busy() ? "…" : (st().actionLabel ?? "Clean")}
      </button>
    </div>
  );
}
