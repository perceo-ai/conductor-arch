import { For, Show, createEffect, createMemo, createResource, createSignal, on, onCleanup } from "solid-js";
import { send } from "@/bridge/client";
import { commitScopeSha, type DiffFileSummary, type WorkspaceChangeScope } from "@/bridge/protocol";
import CompactSelect, { type CompactSelectOption } from "@/components/CompactSelect";
import Diff from "@/components/Diff";
import Icon from "@/components/Icon";
import { parseCommitLog, shortSha } from "@/lib/commitLog";
import { langFromPath } from "@/lib/highlight";
import { materialFileIcon } from "@/lib/materialFileIcons";
import { openCommitInCenter, openFileInCenter } from "./openFileBridge";
import { refreshOnGitChange } from "@/store/gitRevision";
import { changesCountStore } from "@/store/changesCount";

// Changes views. The scope selector picks which set of changes the panel lists
// — everything since the review base, uncommitted work, or one commit — and the
// same scope travels with a file when it is opened, so the file's diff shows
// that scope's changes rather than everything since the base.

const ALL_SCOPE = "all";
const UNCOMMITTED_SCOPE = "uncommitted";
const COMMIT_PREFIX = "commit:";

/** Encode a scope as a CompactSelect option value. */
function scopeToValue(scope: WorkspaceChangeScope): string {
  const sha = commitScopeSha(scope);
  return sha ? `${COMMIT_PREFIX}${sha}` : scope === "all" ? ALL_SCOPE : UNCOMMITTED_SCOPE;
}

function valueToScope(value: string): WorkspaceChangeScope {
  if (value.startsWith(COMMIT_PREFIX)) {
    return { commit: { sha: value.slice(COMMIT_PREFIX.length) } };
  }
  return value === ALL_SCOPE ? "all" : "uncommitted";
}

function Counts(props: { file: DiffFileSummary }) {
  if (props.file.additions == null || props.file.deletions == null) {
    return <span class="ws-file-summary-counts">binary</span>;
  }
  return (
    <span class="ws-file-summary-counts">
      <span class="ws-file-additions">+{props.file.additions}</span>
      <span class="ws-file-deletions">-{props.file.deletions}</span>
    </span>
  );
}

function ChangeRow(props: {
  file: DiffFileSummary;
  onOpen?: (path: string) => void;
}) {
  const icon = () => materialFileIcon(props.file.path);
  return (
    <button
      class="ws-file-row ws-change-row"
      onClick={() => props.onOpen?.(props.file.path)}
    >
      <img
        class="ws-material-icon ws-file-kind-icon"
        src={icon().src}
        title={icon().title}
        alt=""
        loading="lazy"
      />
      <span class="ws-file-name">{props.file.path}</span>
      <Counts file={props.file} />
    </button>
  );
}

/** `null` when the read failed, so a background re-read can keep what is shown. */
async function readChanges(
  workspace: string,
  scope: WorkspaceChangeScope,
): Promise<DiffFileSummary[] | null> {
  try {
    const res = await send({ type: "get_workspace_changes", workspace, scope });
    return res.type === "workspace_changes" ? res.files : null;
  } catch {
    return null;
  }
}

async function readCommits(workspace: string) {
  try {
    const res = await send({ type: "get_recent_commits", workspace, limit: 15 });
    return res.type === "recent_commits" ? parseCommitLog(res.log) : null;
  } catch {
    return null;
  }
}

async function readDiff(
  workspace: string,
  path: string | undefined,
  scope: WorkspaceChangeScope,
): Promise<string | null> {
  try {
    const res = await send({ type: "get_workspace_diff", workspace, path, scope });
    return res.type === "workspace_diff" ? res.diff : null;
  } catch {
    return null;
  }
}

export function ChangesRows(props: {
  workspace: string;
  defaultScope?: WorkspaceChangeScope;
  openFile?: (path: string, scope: WorkspaceChangeScope) => void;
  /** Drive the Changes tab badge with this list's length (the tab's own panel only). */
  reportCount?: boolean;
}) {
  const [scope, setScope] = createSignal<WorkspaceChangeScope>(props.defaultScope ?? "uncommitted");

  const [changes, { mutate: setChanges }] = createResource(
    () => [props.workspace, scopeToValue(scope())] as const,
    async ([ws]) => (await readChanges(ws, scope())) ?? [],
  );

  const [commits, { mutate: setCommits }] = createResource(
    () => props.workspace,
    async (ws) => (await readCommits(ws)) ?? [],
  );

  // The tab badge counts what this list shows, in whatever mode it is in.
  // Only a settled list for the current workspace is reported: during a
  // workspace or mode switch `latest` still holds the previous list.
  if (props.reportCount) {
    createEffect(() => {
      const ws = props.workspace;
      if (changes.state !== "ready") return;
      changesCountStore.report(ws, changes.latest?.length ?? 0);
    });
    createEffect(on(() => props.workspace, (ws) => onCleanup(() => changesCountStore.withdraw(ws))));
  }

  // Re-read in place when the daemon says the worktree moved (an agent or
  // editor wrote a file, a commit landed) or the window regains focus. In
  // place, so the list does not flash "loading" on every write; and a failed
  // re-read keeps what is on screen.
  refreshOnGitChange(
    () => props.workspace,
    async () => {
      const ws = props.workspace;
      const sc = scope();
      const [files, log] = await Promise.all([readChanges(ws, sc), readCommits(ws)]);
      if (ws !== props.workspace) return;
      if (files && scopeToValue(sc) === scopeToValue(scope())) setChanges(files);
      if (log) setCommits(log);
    },
  );

  const options = createMemo<CompactSelectOption[]>(() => [
    { value: ALL_SCOPE, label: "All changes" },
    { value: UNCOMMITTED_SCOPE, label: "Uncommitted" },
    ...(commits() ?? []).map((commit) => ({
      value: `${COMMIT_PREFIX}${commit.sha}`,
      label: `${shortSha(commit.sha)} ${commit.subject}`.trim(),
      group: "Recent commits",
    })),
  ]);

  return (
    <div class="ws-file-summary-panel">
      <div class="ws-changes-header">
        <span class="ws-changes-title">Changes</span>
        <CompactSelect
          class="ws-changes-scope"
          placement="down"
          title="Which changes to list"
          value={scopeToValue(scope())}
          options={options()}
          onChange={(value) => {
            const next = valueToScope(value);
            setScope(next);
          }}
        />
        {/* The scope list replaced the old recent-commits rows, which were the
            only way to open a whole commit's diff. Keep that reachable. */}
        <Show when={commitScopeSha(scope())}>
          {(sha) => (
            <button
              class="ws-changes-commit-open"
              title="Open the full commit diff"
              onClick={() => openCommitInCenter(props.workspace, sha())}
            >
              <Icon name="git-compare" />
            </button>
          )}
        </Show>
      </div>
      <div class="ws-file-list ws-change-list">
        <Show
          when={(changes() ?? []).length > 0}
          fallback={<div class="empty-state">{changes.loading ? "Loading…" : "No changes"}</div>}
        >
          <For each={changes()}>
            {(file) => (
              <ChangeRow
                file={file}
                onOpen={(path) => props.openFile?.(path, scope())}
              />
            )}
          </For>
        </Show>
      </div>
    </div>
  );
}

export function DiffView(props: {
  workspace: string;
  path?: string;
  scope?: WorkspaceChangeScope;
}) {
  const key = () => [props.workspace, props.path, scopeToValue(props.scope ?? "all")] as const;
  const [diff, { mutate: setDiff }] = createResource(
    key,
    async ([ws, path]) => (await readDiff(ws, path, props.scope ?? "all")) ?? "",
  );
  refreshOnGitChange(
    () => props.workspace,
    async () => {
      const before = key();
      const text = await readDiff(before[0], before[1], props.scope ?? "all");
      const after = key();
      if (text != null && before.every((part, i) => part === after[i])) setDiff(text);
    },
  );
  return (
    <div class="ws-diff-view">
      <Show when={!diff.loading} fallback={<div class="empty-state">Loading diff…</div>}>
        <Show when={(diff() ?? "").trim()} fallback={<div class="empty-state">No diff</div>}>
          <Diff text={diff()!} defaultLang={props.path ? langFromPath(props.path) : undefined} />
        </Show>
      </Show>
    </div>
  );
}

export default function ChangesTab(props: { workspace: string }) {
  return (
    <div class="ws-changes-tab">
      <ChangesRows
        workspace={props.workspace}
        defaultScope="all"
        reportCount
        openFile={(path, scope) => openFileInCenter(props.workspace, path, scope)}
      />
    </div>
  );
}
