import { For, Show, Suspense, createMemo } from "solid-js";
import { visiblePanelIds, type LayoutLeaf, type PanelId } from "@/lib/layout";
import { panelDescriptor } from "@/lib/panelRegistry";
import { layoutStore } from "@/store/layout";
import { workspacesStore } from "@/store/workspaces";
import { ReviewPromptButton } from "@/pages/WorkspaceTabs";
import Icon from "./Icon";
import { openContextMenu, openContextMenuFromKeyboard, type ContextMenuItem } from "./ContextMenu";
import { announceLayout } from "./LayoutControls";
import { usePanelDnd } from "./PanelDnd";
import { useWorkbenchCompact } from "./workbenchCompact";
import { configuredShortcut } from "@/lib/configuredShortcut";
import type { ShortcutAction } from "@/lib/shortcuts";
import { changesBadge, changesCountStore } from "@/store/changesCount";

const PANEL_SHORTCUTS: Partial<Record<PanelId, ShortcutAction>> = {
  changes: "show-changes",
  files: "show-files",
  checks: "show-checks",
  summary: "show-summary",
  terminal: "toggle-terminal",
};

function domId(leafId: string, panel: PanelId, suffix: string) {
  const safe = (value: string) => value.replace(/[^a-zA-Z0-9_-]/g, "-");
  return `workbench-${safe(leafId)}-${safe(panel)}-${suffix}`;
}

/**
 * One leaf of the split tree: a tab bar plus the active panel's body.
 *
 * DOM contract for the drag layer (PanelDndController measures this, it does
 * not own it): the root carries `data-leaf-id`, the tab bar is the leaf's own
 * `[data-tab-bar]` child — so its height can be measured rather than hardcoded
 * — and each tab shell carries `data-tab-index`.
 */
export default function PanelLeaf(props: { leaf: LayoutLeaf; workspace: string }) {
  const dnd = usePanelDnd();
  const workbenchCompact = useWorkbenchCompact();
  // A compact workbench is nothing but its chat column, so a chat leaf the
  // preset left collapsed renders open here rather than leaving the pane a
  // bare rail. The stored layout is untouched: the focused pane still shows
  // the leaf collapsed.
  const collapsed = () => props.leaf.collapsed && !workbenchCompact.active();
  const panels = () => props.leaf.panels;
  const activeId = () => panels()[Math.max(0, Math.min(props.leaf.active, panels().length - 1))];
  const activeDescriptor = () => (activeId() ? panelDescriptor(activeId()) : undefined);
  const row = () => workspacesStore.row(props.workspace);
  const tabCount = (id: PanelId) => {
    const workspace = row();
    if (!workspace) return "";
    if (id === "summary" && (workspace.openTasks > 0 || workspace.blockedTasks > 0)) {
      return String(workspace.blockedTasks > 0 ? workspace.blockedTasks : workspace.openTasks);
    }
    if (id === "changes") {
      // Exactly what the Changes panel lists; see store/changesCount.ts.
      return changesBadge(changesCountStore.listed(props.workspace), workspace.changedFiles);
    }
    if (id === "checks" && (workspace.activeSessions > 0 || workspace.runRunning)) {
      return workspace.runRunning ? "run" : String(workspace.activeSessions);
    }
    return "";
  };
  // A compact leaf holding a single panel is chrome-free; anything else needs a
  // strip to choose between its tabs. A collapsed leaf is nothing *but* the
  // strip, so it always renders one. Edit mode renders it too, even for a
  // compact single-panel leaf — the strip is that leaf's only drag handle
  // (`.workbench-tablist-single`'s display is then toggled back on by the
  // `.workbench-editing` CSS override, not by this condition).
  const showTabs = createMemo(() => props.leaf.display === "tabs" || panels().length > 1);
  const showTabBar = () => showTabs() || collapsed() || layoutStore.editing();

  function activate(id: PanelId) {
    layoutStore.activatePanel(id);
  }

  function focusTab(index: number) {
    const list = panels();
    const id = list[Math.max(0, Math.min(index, list.length - 1))];
    if (!id) return;
    activate(id);
    queueMicrotask(() => document.getElementById(domId(props.leaf.id, id, "tab"))?.focus());
  }

  function navigateTabs(event: KeyboardEvent, index: number) {
    const last = panels().length - 1;
    let next: number | undefined;
    if (event.key === "ArrowLeft") next = index === 0 ? last : index - 1;
    if (event.key === "ArrowRight") next = index === last ? 0 : index + 1;
    if (event.key === "Home") next = 0;
    if (event.key === "End") next = last;
    if (next === undefined) return;
    event.preventDefault();
    focusTab(next);
  }

  /** The last panel on screen has nowhere to go — closing it would blank the workbench. */
  function canHide(id: PanelId) {
    return visiblePanelIds(layoutStore.layout()).filter((candidate) => candidate !== id).length > 0;
  }

  /**
   * Start a drag from a press on the tab bar — but only where a drag is what
   * the press means, and for the tab actually under the pointer.
   *
   * The bar is the drag surface, so the naive "whole tablist" handler also
   * armed a drag on Hide, Collapse and Review. Those only `stopPropagation` on
   * *click*, so a press-jitter-release on any of them (5px is enough, the
   * threshold is 4) committed a panel move instead of the button's action.
   * Anything that is not a tab shell, and is not the bar's own empty area,
   * starts nothing; `[data-no-drag]` covers the controls that live inside a
   * tab shell, where the empty-area rule cannot see them.
   *
   * The panel dragged is the one whose shell was pressed, read off the DOM
   * rather than assumed: passing `activeId()` meant grabbing any tab always
   * moved the leaf's *active* panel, so dragging an inactive tab silently
   * moved a different one. A press on the bar's empty area has no tab to name,
   * and falls back to the active panel.
   */
  function beginDrag(event: PointerEvent) {
    const target = event.target instanceof Element ? event.target : null;
    if (!target || target.closest("[data-no-drag]")) return;
    const shell = target.closest<HTMLElement>("[data-tab-index]");
    if (!shell && target !== event.currentTarget) return;
    dnd.begin(event, shell?.dataset.panelId ?? activeId());
  }

  function panelMenu(id: PanelId): ContextMenuItem[] {
    const descriptor = panelDescriptor(id);
    if (!descriptor || !canHide(id)) return [];
    return [
      {
        label: `Hide ${descriptor.title}`,
        run: () => {
          layoutStore.removePanel(id);
          announceLayout(`${descriptor.title} hidden.`);
        },
      },
    ];
  }

  return (
    <section
      class="workbench-leaf"
      classList={{
        "workbench-leaf-collapsed": collapsed(),
        "workbench-leaf-compact": !showTabs(),
      }}
      data-leaf-id={props.leaf.id}
      tabIndex={-1}
      onFocusIn={() => layoutStore.setFocusedLeaf(props.leaf.id)}
    >
      <Show when={showTabBar()}>
        <div
          class="workbench-tablist command-center-strip ws-right-tabs"
          classList={{ "workbench-tablist-single": panels().length === 1 }}
          data-tab-bar=""
          role="tablist"
          aria-label="Workbench panels"
          // The bar is the drag surface, but only in edit mode — outside it
          // there is deliberately no pointerdown handler at all, so a plain
          // click can never accidentally start a drag. `beginDrag` decides
          // which presses on the bar actually mean "drag", and which panel.
          onPointerDown={layoutStore.editing() ? beginDrag : undefined}
        >
          <For each={panels()}>
            {(id, index) => {
              const descriptor = panelDescriptor(id);
              if (!descriptor) return null;
              const selected = () => activeId() === id;
              return (
                <div
                  class="workbench-tab-shell"
                  data-panel-id={id}
                  data-tab-index={index()}
                  onContextMenu={(event) => openContextMenu(event, panelMenu(id))}
                >
                  <button
                    id={domId(props.leaf.id, id, "tab")}
                    class="nav-button workbench-tab"
                    classList={{ "nav-button-active": selected() }}
                    role="tab"
                    aria-selected={selected()}
                    aria-controls={domId(props.leaf.id, id, "panel")}
                    tabIndex={selected() ? 0 : -1}
                    data-shortcut={PANEL_SHORTCUTS[id] ? configuredShortcut(PANEL_SHORTCUTS[id]!) : undefined}
                    onClick={() => activate(id)}
                    onKeyDown={(event) => {
                      if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) {
                        openContextMenuFromKeyboard(event, panelMenu(id));
                      } else {
                        navigateTabs(event, index());
                      }
                    }}
                  >
                    <span>{descriptor.title}</span>
                    <Show when={tabCount(id)}>
                      {(count) => <span class="nav-button-count">{count()}</span>}
                    </Show>
                  </button>
                  <Show when={layoutStore.editing() && canHide(id)}>
                    <button
                      class="workbench-tab-close"
                      // Inside the tab shell, so the "not a tab shell" rule in
                      // beginDrag cannot exclude it: say so explicitly.
                      data-no-drag=""
                      aria-label={`Hide ${descriptor.title}`}
                      title={`Hide ${descriptor.title}`}
                      onClick={(event) => {
                        event.stopPropagation();
                        layoutStore.removePanel(id);
                        announceLayout(`${descriptor.title} hidden.`);
                      }}
                    >
                      <Icon name="x" />
                    </button>
                  </Show>
                </div>
              );
            }}
          </For>
          <Show when={panels().includes("changes")}>
            <ReviewPromptButton workspace={props.workspace} />
          </Show>
          <Show when={layoutStore.editing()}>
            <button
              class="workbench-leaf-collapse-btn"
              data-no-drag=""
              aria-label={props.leaf.collapsed ? "Expand panel" : "Collapse panel"}
              title={props.leaf.collapsed ? "Expand panel" : "Collapse panel"}
              onClick={(event) => {
                event.stopPropagation();
                layoutStore.setCollapsed(props.leaf.id, !props.leaf.collapsed);
              }}
            >
              <Icon name={props.leaf.collapsed ? "chevron-down" : "chevron-up"} />
            </button>
          </Show>
        </div>
      </Show>

      <Show when={!collapsed()}>
        <Show when={activeDescriptor()} keyed>
          {(descriptor) => {
            const Component = descriptor.component;
            return (
              <div
                id={domId(props.leaf.id, descriptor.id, "panel")}
                class="workbench-panel-body ws-right-body"
                role={showTabBar() ? "tabpanel" : undefined}
                aria-labelledby={showTabBar() ? domId(props.leaf.id, descriptor.id, "tab") : undefined}
                aria-label={showTabBar() ? undefined : descriptor.title}
                data-panel-id={descriptor.id}
                data-panel-kind={descriptor.kind}
              >
                <Suspense><Component workspace={props.workspace} /></Suspense>
              </div>
            );
          }}
        </Show>
      </Show>
    </section>
  );
}
