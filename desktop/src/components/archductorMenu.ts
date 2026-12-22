import type { Archductor } from "@/bridge/protocol";
import { archductorsStore, dialogs, nav, toastsStore } from "@/store";
import type { ContextMenuItem } from "./ContextMenu";

// Actions on one Archductor, shared by its sidebar row's context menu and the
// "…" menu on its page. Failures surface as toasts, never silently.

function run(label: string, p: Promise<unknown>): void {
  void p.catch((err) => toastsStore.error(`${label} failed: ${(err as Error).message}`));
}

export function renameArchductor(archductor: Archductor): void {
  dialogs.open({
    kind: "confirm",
    title: `Rename ${archductor.name}`,
    message: "Give the Archductor a new name.",
    confirmLabel: "Rename",
    input: { label: "New name", initialValue: archductor.name },
    onConfirm: (value) => {
      if (value && value !== archductor.name) run("Rename", archductorsStore.rename(archductor.id, value));
    },
  });
}

export function editArchductorTargets(archductor: Archductor): void {
  dialogs.open({ kind: "archductor-targets", id: archductor.id });
}

export function toggleArchductorPaused(archductor: Archductor): void {
  const paused = !archductor.watch_paused;
  run(paused ? "Pause watch updates" : "Resume watch updates", archductorsStore.setPaused(archductor.id, paused));
}

export function deleteArchductor(archductor: Archductor): void {
  dialogs.open({
    kind: "confirm",
    title: `Delete ${archductor.name}`,
    message: `Delete ${archductor.name}? Its chat is closed and its target list dropped. The workspaces and chats it watched are not touched.`,
    confirmLabel: "Delete",
    destructive: true,
    onConfirm: () =>
      run(
        "Delete",
        archductorsStore.remove(archductor.id).then(() => {
          if (nav.activePage() === "archductor" && nav.selectedArchductor() === archductor.id) {
            nav.goToDashboard();
          }
        }),
      ),
  });
}

export function archductorMenuItems(archductor: Archductor): ContextMenuItem[] {
  return [
    { label: "Open", run: () => nav.selectArchductor(archductor.id) },
    { label: "Rename…", icon: "pencil", run: () => renameArchductor(archductor) },
    { label: "Edit targets…", icon: "eye", run: () => editArchductorTargets(archductor) },
    {
      label: archductor.watch_paused ? "Resume watch updates" : "Pause watch updates",
      run: () => toggleArchductorPaused(archductor),
    },
    { label: "Delete…", destructive: true, run: () => deleteArchductor(archductor) },
  ];
}
