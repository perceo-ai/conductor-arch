import { For, Show, createMemo, createSignal } from "solid-js";
import { repositoriesStore, threadsStore, workspacesStore } from "@/store";
import Icon from "@/components/Icon";
import { titleCaseWorkspace } from "@/lib/text";
import {
  chatBox,
  filterPickerGroups,
  selectionSummary,
  toggleChat,
  toggleWorkspace,
  workspaceBox,
  workspaceHint,
  type PickerGroup,
  type TargetSelection,
} from "@/lib/archductorTargets";

// What an Archductor should watch: every open workspace, grouped by
// repository, with its open chats beneath it. The selection rules (a picked
// workspace implies its chats; some chats picked = partial) live in
// lib/archductorTargets.ts. Shared by the target dialog and the create form.

/** The picker's rows, from the inventory the sidebar already holds. */
export function pickerGroups(): PickerGroup[] {
  const groups: PickerGroup[] = [];
  const known = new Set(repositoriesStore.state.order);
  const repos = [...repositoriesStore.state.order];
  // A workspace whose repository is not (yet) in the repository list still
  // belongs somewhere.
  for (const name of workspacesStore.state.order) {
    const repo = workspacesStore.row(name)?.repository ?? "";
    if (!known.has(repo)) {
      known.add(repo);
      repos.push(repo);
    }
  }
  for (const repository of repos) {
    const workspaces = workspacesStore.state.order
      .filter((name) => {
        const row = workspacesStore.row(name);
        return row != null && row.repository === repository && row.status !== "archived";
      })
      .map((name) => ({
        name,
        chats: threadsStore
          .list(name)
          .filter((thread) => thread.provider !== "shell")
          .map((thread) => ({ threadId: thread.id, title: thread.title || `Chat #${thread.id}` })),
      }));
    if (workspaces.length > 0) groups.push({ repository, workspaces });
  }
  return groups;
}

function Box(props: { state: "on" | "part" | "off" | "implied" }) {
  return (
    <span class="arch-box" classList={{ [props.state]: props.state !== "off" }} aria-hidden="true">
      <Show when={props.state === "on" || props.state === "implied"}>
        <Icon name="check" />
      </Show>
    </span>
  );
}

export function ArchductorTargetPicker(props: {
  initial: TargetSelection;
  saveLabel: string;
  busy?: boolean;
  error?: string | null;
  onSave: (selection: TargetSelection) => void;
  onCancel: () => void;
}) {
  const [selection, setSelection] = createSignal<TargetSelection>(props.initial);
  const [query, setQuery] = createSignal("");
  const groups = createMemo(() => filterPickerGroups(pickerGroups(), query()));

  return (
    <div class="dialog-form arch-picker-form">
      <label class="arch-picker-search">
        <Icon name="search" />
        <input
          value={query()}
          placeholder="Filter workspaces and chats"
          aria-label="Filter workspaces and chats"
          onInput={(e) => setQuery(e.currentTarget.value)}
        />
      </label>
      <div class="arch-picker" role="list">
        <Show
          when={groups().length > 0}
          fallback={
            <div class="arch-picker-empty">
              {query().trim() ? "Nothing matches the filter." : "No open workspaces to watch yet."}
            </div>
          }
        >
          <For each={groups()}>
            {(group) => (
              <>
                <div class="arch-pick-repo">{group.repository}</div>
                <For each={group.workspaces}>
                  {(workspace) => {
                    const box = () => workspaceBox(selection(), workspace.name);
                    // The hint counts every open chat, not just the ones a filter left.
                    const chatCount = () =>
                      threadsStore.list(workspace.name).filter((thread) => thread.provider !== "shell").length;
                    return (
                      <>
                        <button
                          type="button"
                          role="checkbox"
                          aria-checked={box() === "on" ? "true" : box() === "part" ? "mixed" : "false"}
                          class="arch-pick"
                          classList={{ on: box() === "on" }}
                          data-workspace={workspace.name}
                          onClick={() => setSelection((current) => toggleWorkspace(current, workspace.name))}
                        >
                          <Box state={box()} />
                          <Icon name="git-branch" />
                          <span class="grow">{titleCaseWorkspace(workspace.name)}</span>
                          <span class="hint">{workspaceHint(selection(), workspace.name, chatCount())}</span>
                        </button>
                        <For each={workspace.chats}>
                          {(chat) => {
                            const state = () => chatBox(selection(), workspace.name, chat.threadId);
                            return (
                              <button
                                type="button"
                                role="checkbox"
                                aria-checked={state() === "off" ? "false" : "true"}
                                aria-disabled={state() === "implied" ? "true" : undefined}
                                class="arch-pick sub"
                                classList={{ on: state() === "on", implied: state() === "implied" }}
                                data-thread-id={chat.threadId}
                                title={
                                  state() === "implied"
                                    ? "Covered by the whole workspace. Unpick the workspace to pick single chats."
                                    : undefined
                                }
                                onClick={() =>
                                  setSelection((current) =>
                                    toggleChat(current, {
                                      threadId: chat.threadId,
                                      workspace: workspace.name,
                                      title: chat.title,
                                    }),
                                  )
                                }
                              >
                                <Box state={state()} />
                                <Icon name="message-circle" />
                                <span class="grow">{chat.title}</span>
                              </button>
                            );
                          }}
                        </For>
                      </>
                    );
                  }}
                </For>
              </>
            )}
          </For>
        </Show>
      </div>
      <span class="dialog-hint">
        A workspace covers all its chats, including ones started later. Pick single chats to watch just those.
      </span>
      <Show when={props.error}>
        <div class="dialog-error">{props.error}</div>
      </Show>
      <div class="arch-picker-foot">
        <span class="summary">{selectionSummary(selection())}</span>
        <button type="button" class="ui-button" onClick={props.onCancel}>
          Cancel
        </button>
        <button
          type="button"
          class="ui-button ui-button-primary"
          disabled={props.busy}
          onClick={() => props.onSave(selection())}
        >
          {props.saveLabel}
        </button>
      </div>
    </div>
  );
}
