// @vitest-environment node
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { firstModel } from "@/lib/models";

// prefs drives the default model new chats start on. Runs in the node env where
// localStorage is absent, so this also exercises the no-localStorage fallback.

describe("prefsStore", () => {
  beforeEach(() => vi.resetModules());
  afterEach(() => vi.unstubAllGlobals());

  it("defaults to a concrete codex model", async () => {
    const { prefsStore } = await import("./prefs");
    expect(prefsStore.state.defaultProvider).toBe("codex");
    // Pinned to the corpus rather than a literal: the id moves whenever the
    // provider retires a model, and a stale literal here would be the only
    // thing still claiming the old one works.
    expect(prefsStore.state.defaultModel).toBe(firstModel("codex"));
    expect(prefsStore.state.defaultModel).not.toBe("");
  });

  it("derives the provider when the default model changes", async () => {
    const { prefsStore } = await import("./prefs");
    prefsStore.setDefaultModel("claude-opus-5");
    expect(prefsStore.state.defaultProvider).toBe("claude");
    expect(prefsStore.state.defaultModel).toBe("claude-opus-5");
  });

  it("seeds the default model for its own provider, first model otherwise", async () => {
    const { prefsStore } = await import("./prefs");
    prefsStore.setDefaultModel("claude-sonnet-5");
    // Same provider as the default → use the exact default model.
    expect(prefsStore.seedModelFor("claude")).toBe("claude-sonnet-5");
    // Different provider → fall back to that provider's first model.
    expect(prefsStore.seedModelFor("codex")).toBe(firstModel("codex"));
  });

  it("defaults appearance to dark / champagne / cozy", async () => {
    const { prefsStore } = await import("./prefs");
    expect(prefsStore.state.theme).toBe("dark");
    expect(prefsStore.state.accent).toBe("champagne");
    expect(prefsStore.state.density).toBe("cozy");
  });

  it("updates appearance prefs through their setters", async () => {
    const { prefsStore } = await import("./prefs");
    prefsStore.setTheme("light");
    prefsStore.setAccent("champagne");
    prefsStore.setDensity("compact");
    expect(prefsStore.state.theme).toBe("light");
    expect(prefsStore.state.accent).toBe("champagne");
    expect(prefsStore.state.density).toBe("compact");
  });

  it("uses legacy appearance once without persisting it again", async () => {
    const storage = new Map<string, string>([
      ["archductor.prefs.v1", JSON.stringify({ theme: "light", accent: "rose", density: "comfortable" })],
    ]);
    vi.stubGlobal("localStorage", {
      getItem: (key: string) => storage.get(key) ?? null,
      setItem: (key: string, value: string) => void storage.set(key, value),
    });

    const { prefsStore } = await import("./prefs");

    expect(prefsStore.state.theme).toBe("light");
    // "rose" is one of the retired accents; it lands on the new default rather
    // than leaving <body> with no lc-accent-* class at all.
    expect(prefsStore.state.accent).toBe("champagne");
    expect(prefsStore.state.density).toBe("comfortable");
    expect(JSON.parse(storage.get("archductor.prefs.v1")!)).not.toMatchObject({
      theme: expect.anything(),
      accent: expect.anything(),
      density: expect.anything(),
    });
  });

  it("tracks the sidebar-collapsed layout flag", async () => {
    const { prefsStore } = await import("./prefs");
    expect(prefsStore.state.sidebarCollapsed).toBe(false);
    prefsStore.setSidebarCollapsed(true);
    expect(prefsStore.state.sidebarCollapsed).toBe(true);
  });

  it("defaults device-local layout preferences", async () => {
    const { prefsStore } = await import("./prefs");
    expect(prefsStore.state.activePresetId).toBe("code");
    prefsStore.setActivePresetId("wide");
    expect(prefsStore.state.activePresetId).toBe("wide");
  });

  it("drops the retired region prefs", async () => {
    const { prefsStore } = await import("./prefs");
    expect("regionSizes" in prefsStore.state).toBe(false);
    expect("collapsedRegions" in prefsStore.state).toBe(false);
    expect(typeof prefsStore.state.activePresetId).toBe("string");
  });

  it("tracks custom keyboard bindings", async () => {
    const { prefsStore } = await import("./prefs");
    expect(prefsStore.state.keybindings).toBe("");
    prefsStore.setKeybindings("palette=ctrl+p; focus=ctrl+shift+f");
    expect(prefsStore.state.keybindings).toBe("palette=ctrl+p; focus=ctrl+shift+f");
  });

  it("exposes a hex for every accent", async () => {
    const { ACCENT_HEX, ACCENT_NAMES } = await import("./prefs");
    expect(ACCENT_HEX.champagne).toBe("#cdb88f");
    for (const name of ACCENT_NAMES) expect(ACCENT_HEX[name]).toMatch(/^#[0-9a-f]{6}$/i);
    expect(ACCENT_NAMES[0]).toBe("champagne");
  });

  it("lands a retired accent on the default", async () => {
    const storage = new Map<string, string>([
      ["archductor.prefs.v1", JSON.stringify({ accent: "blue" })],
    ]);
    vi.stubGlobal("localStorage", {
      getItem: (key: string) => storage.get(key) ?? null,
      setItem: (key: string, value: string) => void storage.set(key, value),
    });
    const { prefsStore } = await import("./prefs");
    expect(prefsStore.state.accent).toBe("champagne");
  });

  it("plays the turn-finished sound by default and persists turning it off across restart", async () => {
    const storage = new Map<string, string>();
    vi.stubGlobal("localStorage", {
      getItem: (k: string) => storage.get(k) ?? null,
      setItem: (k: string, v: string) => void storage.set(k, v),
    });
    const first = await import("./prefs");
    expect(first.prefsStore.state.turnSound).toBe(true);
    expect(first.prefsStore.state.turnSoundSuppressWhenViewing).toBe(false);
    first.prefsStore.setTurnSound(false);
    first.prefsStore.setTurnSoundSuppressWhenViewing(true);

    // A fresh module load is what an app restart looks like to the store.
    vi.resetModules();
    const second = await import("./prefs");
    expect(second.prefsStore.state.turnSound).toBe(false);
    expect(second.prefsStore.state.turnSoundSuppressWhenViewing).toBe(true);
  });
});
