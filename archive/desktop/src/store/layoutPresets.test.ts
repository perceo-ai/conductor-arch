// @vitest-environment node
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ArchcarRequest, ArchcarResponse, LayoutPresetRecord } from "@/bridge/protocol";
import type { Layout, LayoutLeaf, LayoutNode } from "@/lib/layout";

function leafHolding(layout: Layout, panelId: string): LayoutLeaf {
  const found: LayoutLeaf[] = [];
  const walk = (node: LayoutNode) => {
    if (node.type === "leaf") {
      if (node.panels.includes(panelId)) found.push(node);
      return;
    }
    walk(node.children[0]);
    walk(node.children[1]);
  };
  walk(layout.root);
  if (found.length === 0) throw new Error(`no leaf holds ${panelId}`);
  return found[0];
}

const send = vi.fn<(request: ArchcarRequest) => Promise<ArchcarResponse>>();
vi.mock("@/bridge/client", () => ({ send }));

function record(id: string, name: string, layout: unknown, hidden: unknown = []): LayoutPresetRecord {
  return {
    id,
    name,
    builtin: ["code", "wide", "review", "watch"].includes(id),
    layout_json: typeof layout === "string" ? layout : JSON.stringify(layout),
    hidden_json: JSON.stringify(hidden),
    created_at: "1",
    updated_at: "1",
  };
}

/**
 * The realm the store reads (nav.tabRealm()). Nothing assigns one in these
 * tests, so it stays nav's UNASSIGNED_REALM placeholder. A literal, not an
 * import: a static import of ./nav would load a Solid instance outside the
 * per-test module reset.
 */
const REALM = "__unassigned__";

async function codeLayout() {
  const { builtinPreset } = await import("@/lib/layoutPresets");
  return builtinPreset("code")!.layout;
}

function responses(records: LayoutPresetRecord[], defaultId?: string) {
  send.mockImplementation(async (request) => {
    if (request.type === "list_layout_presets") return { type: "layout_presets", presets: records };
    if (request.type === "get_settings") {
      return {
        type: "settings",
        scope: request.repository ?? "global",
        toml: defaultId
          ? `[customization.view]\ndefault_layout_preset = "${defaultId}"\n`
          : "[customization.view]\ntheme = \"dark\"\n",
      };
    }
    if (request.type === "save_layout_preset") return { type: "layout_preset_saved", preset: request.preset };
    return { type: "ack" };
  });
}

describe("layoutPresetsStore", () => {
  beforeEach(() => {
    vi.resetModules();
    vi.useRealTimers();
    send.mockReset();
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("loads built-ins first, sanitizes remote users, and restores the workspace's preset", async () => {
    const unknown = vi.spyOn(console, "warn").mockImplementation(() => {});
    const layout = await codeLayout();
    leafHolding(layout, "summary").panels.push("future-panel");
    responses([record("custom-two", "Zeta", layout), record("code", "Server Code", layout)]);
    const { prefsStore } = await import("./prefs");
    prefsStore.setWorkspacePreset(REALM, "alpha", "custom-two");
    const { layoutPresetsStore } = await import("./layoutPresets");

    await layoutPresetsStore.load("demo", "alpha");

    expect(layoutPresetsStore.presets().map((preset) => preset.name)).toEqual([
      "Code",
      "Wide",
      "Review",
      "Watch",
      "Zeta",
    ]);
    expect(layoutPresetsStore.activeId()).toBe("custom-two");
    expect(leafHolding(layoutPresetsStore.activePreset()!.layout, "summary").panels).not.toContain("future-panel");
    expect(unknown).toHaveBeenCalledOnce();
  });

  it("falls back once for invalid JSON and chooses project default before Code", async () => {
    responses([record("broken", "Broken", "{"), record("custom-default", "Default", await codeLayout())], "custom-default");
    const { prefsStore } = await import("./prefs");
    prefsStore.setWorkspacePreset(REALM, "alpha", "missing-on-daemon");
    const { toastsStore } = await import("./toasts");
    const error = vi.spyOn(toastsStore, "error");
    const { layoutPresetsStore } = await import("./layoutPresets");

    await layoutPresetsStore.load("demo", "alpha");

    expect(layoutPresetsStore.activeId()).toBe("custom-default");
    expect(error).toHaveBeenCalledOnce();
    expect(layoutPresetsStore.presets().find((preset) => preset.id === "broken")?.layout)
      .toEqual((await import("@/lib/layoutPresets")).builtinPreset("code")!.layout);

    prefsStore.setWorkspacePreset(REALM, "beta", "still-missing");
    responses([], "also-missing");
    await layoutPresetsStore.load("demo", "beta");
    expect(layoutPresetsStore.activeId()).toBe("code");
  });

  it("opens an unseen workspace on the default layout, not the last one used", async () => {
    // The whole point of per-workspace memory: a workspace nobody has opened
    // gets the project default, even though another workspace was just left on
    // something else. Before this, the single global active id leaked across.
    responses([record("custom-default", "Default", await codeLayout())], "custom-default");
    const { prefsStore } = await import("./prefs");
    const { layoutPresetsStore } = await import("./layoutPresets");

    await layoutPresetsStore.load("demo", "alpha");
    expect(layoutPresetsStore.activeId()).toBe("custom-default");

    // alpha moves to Review and is remembered there; beta has no record.
    expect(layoutPresetsStore.select("review")).toBe(true);
    expect(prefsStore.workspacePreset(REALM, "alpha")).toBe("review");

    layoutPresetsStore.applyForWorkspace("beta");
    expect(layoutPresetsStore.activeId()).toBe("custom-default");
    expect(prefsStore.workspacePreset(REALM, "beta")).toBe("custom-default");

    // …and going back to alpha restores Review.
    layoutPresetsStore.applyForWorkspace("alpha");
    expect(layoutPresetsStore.activeId()).toBe("review");
  });

  it("falls back to the default when a workspace's remembered preset is gone", async () => {
    responses([record("custom-default", "Default", await codeLayout())], "custom-default");
    const { prefsStore } = await import("./prefs");
    prefsStore.setWorkspacePreset(REALM, "alpha", "deleted-on-daemon");
    const { layoutPresetsStore } = await import("./layoutPresets");

    await layoutPresetsStore.load("demo", "alpha");

    expect(layoutPresetsStore.activeId()).toBe("custom-default");
    expect(prefsStore.workspacePreset(REALM, "alpha")).toBe("custom-default");
  });

  it("records the fork a layout edit creates against the workspace on screen", async () => {
    // Editing a built-in forks it into a new preset. Without recording that
    // fork, reopening the workspace would restore the built-in it came from
    // and the edit would look lost.
    vi.useFakeTimers();
    responses([]);
    const { prefsStore } = await import("./prefs");
    const { layoutStore } = await import("./layout");
    const { layoutPresetsStore } = await import("./layoutPresets");
    await layoutPresetsStore.load("demo", "alpha");
    expect(layoutPresetsStore.activeId()).toBe("code");

    layoutStore.removePanel("summary");
    const forked = layoutStore.activePreset().id;

    expect(forked).not.toBe("code");
    expect(prefsStore.workspacePreset(REALM, "alpha")).toBe(forked);
  });

  it("warns when a stored layout was silently replaced, not just when its JSON is unparseable", async () => {
    // The exact case the spec says will happen — a version-1 record, for which
    // there is no migration path — parses fine, so the old `try/catch` around
    // `JSON.parse` never fired: the record came back as Code with no toast,
    // and the first subsequent edit persisted the Code tree over it.
    responses([record("legacy", "Legacy", { version: 1, regions: { left: {}, center: {} } })]);
    const { toastsStore } = await import("./toasts");
    const error = vi.spyOn(toastsStore, "error");
    const { layoutPresetsStore } = await import("./layoutPresets");

    await layoutPresetsStore.load("demo");

    expect(error).toHaveBeenCalledOnce();
    expect(String(error.mock.calls[0][0])).toContain("restored with Code");
    expect(layoutPresetsStore.presets().find((preset) => preset.id === "legacy")?.layout)
      .toEqual((await import("@/lib/layoutPresets")).builtinPreset("code")!.layout);
  });

  it("does not warn for a stored layout that only needed repairing", async () => {
    // A tree that survives sanitising — a clamped ratio, a dropped duplicate —
    // is still the user's layout, so the "we replaced it" toast must not fire.
    const layout = await codeLayout();
    (layout.root as { ratio: number }).ratio = 42;
    responses([record("repairable", "Repairable", layout)]);
    const { toastsStore } = await import("./toasts");
    const error = vi.spyOn(toastsStore, "error");
    const { layoutPresetsStore } = await import("./layoutPresets");

    await layoutPresetsStore.load("demo");

    expect(error).not.toHaveBeenCalled();
    const stored = layoutPresetsStore.presets().find((preset) => preset.id === "repairable")!;
    expect((stored.layout.root as { ratio: number }).ratio).toBeLessThan(1);
    expect(leafHolding(stored.layout, "chat").panels).toEqual(["chat"]);
  });

  it("forks a built-in once and debounces exactly one remote save for 250ms", async () => {
    vi.useFakeTimers();
    responses([]);
    const { layoutPresetsStore } = await import("./layoutPresets");
    const { layoutStore } = await import("./layout");
    await layoutPresetsStore.load();
    send.mockClear();

    layoutStore.setRatio((layoutStore.layout().root as { id: string }).id, 0.4);
    layoutStore.setCollapsed(leafHolding(layoutStore.layout(), "chat").id, true);
    layoutStore.removePanel("files");
    const fork = layoutStore.activePreset().id;
    layoutStore.removePanel("summary");
    expect(fork).toMatch(/^custom-/);
    expect(layoutStore.activePreset().id).toBe(fork);
    await vi.advanceTimersByTimeAsync(249);
    expect(send).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);

    expect(send).toHaveBeenCalledOnce();
    expect(send.mock.calls[0][0]).toMatchObject({
      type: "save_layout_preset",
      preset: { id: fork, builtin: false },
    });
    const request = send.mock.calls[0][0];
    if (request.type !== "save_layout_preset") throw new Error("expected save request");
    const savedLayout = JSON.parse(request.preset.layout_json) as Layout;
    // Ratios are proportions, so they travel with the preset; the tree that
    // ships is exactly the tree on screen.
    expect(savedLayout.version).toBe(2);
    expect((savedLayout.root as { ratio: number }).ratio).toBeCloseTo(0.4);
    expect(leafHolding(savedLayout, "chat").collapsed).toBe(true);
  });

  it("keeps local edits when sync fails and offers one retry toast", async () => {
    vi.useFakeTimers();
    responses([]);
    const { layoutPresetsStore } = await import("./layoutPresets");
    const { layoutStore } = await import("./layout");
    const { toastsStore } = await import("./toasts");
    await layoutPresetsStore.load();
    const push = vi.spyOn(toastsStore, "push");
    send.mockRejectedValueOnce(new Error("offline"));

    layoutStore.removePanel("files");
    const local = structuredClone(layoutStore.layout());
    await vi.advanceTimersByTimeAsync(250);

    expect(layoutStore.layout()).toEqual(local);
    expect(push).toHaveBeenCalledOnce();
    expect(push.mock.calls[0][1]).toBe("error");
    expect(push.mock.calls[0][3]?.label).toBe("Retry");
  });

  it("selects immediately, protects built-ins, deletes users, and sets a project default", async () => {
    responses([record("custom-one", "Mine", await codeLayout())]);
    const { layoutPresetsStore } = await import("./layoutPresets");
    await layoutPresetsStore.load("demo");
    send.mockClear();

    expect(layoutPresetsStore.select("wide")).toBe(true);
    expect(layoutPresetsStore.activeId()).toBe("wide");
    expect(await layoutPresetsStore.delete("wide")).toBe(false);
    expect(send).not.toHaveBeenCalled();
    expect(await layoutPresetsStore.delete("custom-one")).toBe(true);
    expect(send).toHaveBeenCalledWith({ type: "delete_layout_preset", id: "custom-one" });

    await layoutPresetsStore.setProjectDefault("demo", "wide");
    expect(send).toHaveBeenCalledWith({
      type: "set_project_default_preset",
      repository: "demo",
      preset_id: "wide",
    });
    expect(layoutPresetsStore.projectDefaultId()).toBe("wide");
  });

  it("drops a debounced save when the daemon changed inside the debounce window", async () => {
    // Edit on daemon A, switch to B before the 250ms timer fires. The queued
    // write must not land on B: it carries A's layout.
    vi.useFakeTimers();
    responses([]);
    const { layoutPresetsStore } = await import("./layoutPresets");
    const { layoutStore } = await import("./layout");
    const { bumpDaemonEpoch } = await import("./daemonEpoch");
    await layoutPresetsStore.load();
    send.mockClear();

    // Queue an edit against daemon A, then switch before the timer fires.
    layoutStore.removePanel("files");
    bumpDaemonEpoch();
    await vi.advanceTimersByTimeAsync(500);

    expect(send).not.toHaveBeenCalled();
  });

  it("still saves a debounced edit when the daemon has not changed", async () => {
    vi.useFakeTimers();
    responses([]);
    const { layoutPresetsStore } = await import("./layoutPresets");
    const { layoutStore } = await import("./layout");
    await layoutPresetsStore.load();
    send.mockClear();

    layoutStore.removePanel("files");
    await vi.advanceTimersByTimeAsync(500);

    expect(send).toHaveBeenCalledWith(
      expect.objectContaining({ type: "save_layout_preset" }),
    );
  });

  it("saves a named working copy and renames user presets", async () => {
    responses([]);
    const { layoutPresetsStore } = await import("./layoutPresets");
    await layoutPresetsStore.load();
    send.mockClear();

    expect(await layoutPresetsStore.saveWorkingCopy("Team layout")).toBe(true);
    const copyId = layoutPresetsStore.activeId();
    expect(copyId).toMatch(/^custom-/);
    expect(layoutPresetsStore.activePreset()?.name).toBe("Team layout");
    expect(await layoutPresetsStore.rename("Team layout 2")).toBe(true);
    expect(layoutPresetsStore.activePreset()).toMatchObject({ id: copyId, name: "Team layout 2" });
    expect(send).toHaveBeenCalledTimes(2);
  });

  it("resolves a late load against the workspace on screen, not the one it was issued for", async () => {
    // Opening beta while alpha's presets are still loading: applyForWorkspace
    // is a no-op until loaded, so it all rests on that in-flight load. It used
    // to apply alpha's preset and save it as beta's remembered choice.
    responses([record("custom-alpha", "Alpha", await codeLayout())], "custom-default");
    const list = send.getMockImplementation()!;
    let release!: () => void;
    const gate = new Promise<void>((resolve) => (release = resolve));
    send.mockImplementation(async (request) => {
      await gate;
      return list(request);
    });
    const { prefsStore } = await import("./prefs");
    prefsStore.setWorkspacePreset(REALM, "alpha", "custom-alpha");
    prefsStore.setWorkspacePreset(REALM, "beta", "review");
    const { layoutPresetsStore } = await import("./layoutPresets");

    const loading = layoutPresetsStore.load("demo", "alpha");
    layoutPresetsStore.applyForWorkspace("beta");
    release();
    await loading;

    expect(layoutPresetsStore.activeId()).toBe("review");
    expect(prefsStore.workspacePreset(REALM, "beta")).toBe("review");
    expect(prefsStore.workspacePreset(REALM, "alpha")).toBe("custom-alpha");
  });

  it("lets the newest load win when an older one replies after it", async () => {
    // Two repositories loaded back to back, the first answering last: its
    // reply must not put back its own project default over the newer one's.
    const layout = await codeLayout();
    const gates: Array<() => void> = [];
    send.mockImplementation(async (request) => {
      if (request.type === "list_layout_presets") {
        return { type: "layout_presets", presets: [record("custom-default", "Default", layout)] };
      }
      if (request.type === "get_settings") {
        await new Promise<void>((resolve) => gates.push(resolve));
        const preset = request.repository === "old" ? "wide" : "custom-default";
        return {
          type: "settings",
          scope: request.repository ?? "global",
          toml: `[customization.view]\ndefault_layout_preset = "${preset}"\n`,
        };
      }
      return { type: "ack" };
    });
    const { layoutPresetsStore } = await import("./layoutPresets");

    const older = layoutPresetsStore.load("old", "alpha");
    const newer = layoutPresetsStore.load("new", "alpha");
    await vi.waitFor(() => expect(gates).toHaveLength(2));
    gates[1]();
    await newer;
    gates[0]();
    await older;

    expect(layoutPresetsStore.projectDefaultId()).toBe("custom-default");
    expect(layoutPresetsStore.activeId()).toBe("custom-default");
  });

  it("opens on a layout picked before startup learned the daemon's realm", async () => {
    // Every other test here stays on the placeholder realm, so none of them
    // sees the correction. A choice recorded under the placeholder has to
    // follow it to the real realm, or it is never read again.
    responses([record("custom-alpha", "Alpha", await codeLayout())]);
    const { nav, UNASSIGNED_REALM } = await import("./nav");
    const { prefsStore } = await import("./prefs");
    const { layoutPresetsStore } = await import("./layoutPresets");
    prefsStore.setWorkspacePreset(UNASSIGNED_REALM, "alpha", "custom-alpha");

    nav.setTabRealm("local");

    expect(prefsStore.workspacePreset("local", "alpha")).toBe("custom-alpha");
    expect(prefsStore.workspacePreset(UNASSIGNED_REALM, "alpha")).toBeUndefined();
    await layoutPresetsStore.load("demo", "alpha");
    expect(layoutPresetsStore.activeId()).toBe("custom-alpha");
  });

  it("holds workspace switches while another repository's defaults are loading", async () => {
    // After a first load for repository A, loading B kept loaded() true. A
    // switch to another of B's workspaces in that window resolved against A's
    // project default and saved it as that workspace's choice, which then
    // beat B's real default when B's reply landed.
    const layout = await codeLayout();
    let releaseB!: () => void;
    const gateB = new Promise<void>((resolve) => (releaseB = resolve));
    send.mockImplementation(async (request) => {
      if (request.type === "list_layout_presets") {
        return { type: "layout_presets", presets: [record("custom-b", "B default", layout)] };
      }
      if (request.type === "get_settings") {
        if (request.repository === "b") await gateB;
        const preset = request.repository === "a" ? "wide" : "custom-b";
        return {
          type: "settings",
          scope: request.repository ?? "global",
          toml: `[customization.view]\ndefault_layout_preset = "${preset}"\n`,
        };
      }
      return { type: "ack" };
    });
    const { prefsStore } = await import("./prefs");
    const { layoutPresetsStore } = await import("./layoutPresets");
    await layoutPresetsStore.load("a", "x");
    expect(layoutPresetsStore.activeId()).toBe("wide");

    const loadingB = layoutPresetsStore.load("b", "y");
    layoutPresetsStore.applyForWorkspace("z");

    // B's defaults are not known yet: nothing may be recorded for z.
    expect(layoutPresetsStore.loaded()).toBe(false);
    expect(prefsStore.workspacePreset(REALM, "z")).toBeUndefined();
    expect(layoutPresetsStore.activeId()).toBe("wide");

    releaseB();
    await loadingB;

    expect(layoutPresetsStore.loaded()).toBe(true);
    expect(layoutPresetsStore.activeId()).toBe("custom-b");
    expect(prefsStore.workspacePreset(REALM, "z")).toBe("custom-b");
  });

  describe("layout picks made before the daemon's realm is known", () => {
    /**
     * Shared localStorage across a simulated relaunch. Picks recorded under
     * the placeholder realm must not outlive the session: on the next launch
     * the correction would re-home them into whichever daemon is active then.
     */
    function stubStorage() {
      const storage = new Map<string, string>();
      vi.stubGlobal("localStorage", {
        getItem: (key: string) => storage.get(key) ?? null,
        setItem: (key: string, value: string) => void storage.set(key, value),
        removeItem: (key: string) => void storage.delete(key),
      });
      return storage;
    }

    async function launch() {
      vi.resetModules();
      const { nav, UNASSIGNED_REALM } = await import("./nav");
      const { prefsStore } = await import("./prefs");
      // Registers the realm-correction wiring.
      await import("./layoutPresets");
      return { nav, UNASSIGNED_REALM, prefsStore };
    }

    afterEach(() => vi.unstubAllGlobals());

    it("do not survive a declared switch and a relaunch to clobber the other daemon's choice", async () => {
      stubStorage();
      const first = await launch();
      first.prefsStore.setWorkspacePreset(first.UNASSIGNED_REALM, "alpha", "review");
      // Declared switch to client B: deliberately no correction/migration.
      first.nav.deferTabRestore({ daemonSwitch: true });
      first.nav.restoreWorkspacePanes("client:b", () => true);
      first.prefsStore.setWorkspacePreset("client:b", "alpha", "wide");

      // Relaunch with client B active from the start.
      const second = await launch();
      second.nav.setTabRealm("client:b");

      expect(second.prefsStore.workspacePreset("client:b", "alpha")).toBe("wide");
    });

    it("still move to the real realm when startup corrects it in the same session", async () => {
      stubStorage();
      const first = await launch();
      first.prefsStore.setWorkspacePreset(first.UNASSIGNED_REALM, "alpha", "review");

      first.nav.setTabRealm("local");

      expect(first.prefsStore.workspacePreset("local", "alpha")).toBe("review");
      // …and, now under a real realm, it is persisted like any other pick.
      const second = await launch();
      expect(second.prefsStore.workspacePreset("local", "alpha")).toBe("review");
      expect(second.prefsStore.workspacePreset(second.UNASSIGNED_REALM, "alpha")).toBeUndefined();
    });
  });
});
