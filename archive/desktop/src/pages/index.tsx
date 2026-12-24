import { Show } from "solid-js";
import { nav } from "@/store";
import { DashboardPage } from "./Dashboard";
import WorkspacePanes from "./WorkspacePanes";
import { HistoryPage } from "./History";
import { SettingsPage } from "./Settings";
import { AchievementsPage } from "./Achievements";
import { AttentionPage } from "./Attention";
import { ArchductorPage } from "./Archductor";

// Each page is a self-contained shell; only the page matching nav.activePage()
// is mounted (see PageStack), so unmounted pages cost nothing.

export function WorkspacePage() {
  return <WorkspacePanes />;
}

export function PageStack() {
  const page = nav.activePage;
  return (
    <div class="content-area">
      <Show when={page() === "dashboard"}>
        <DashboardPage />
      </Show>
      <Show when={page() === "history"}>
        <HistoryPage />
      </Show>
      <Show when={page() === "workspace" || page() === "review"}>
        <WorkspacePage />
      </Show>
      <Show when={page() === "settings"}>
        <SettingsPage />
      </Show>
      <Show when={page() === "achievements"}>
        <AchievementsPage />
      </Show>
      <Show when={page() === "attention"}>
        <AttentionPage />
      </Show>
      <Show when={page() === "archductor"}>
        <ArchductorPage />
      </Show>
    </div>
  );
}
