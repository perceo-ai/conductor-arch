import { createStore } from "solid-js/store";
import { CHAT_PROVIDERS, MODELS, firstModel, providerForModel } from "@/lib/models";

// Renderer-local user preferences, persisted to localStorage. Kept out of the
// archcar TOML settings on purpose: these are per-machine UI defaults (which
// model a brand-new chat starts on), not project config, so they don't need to
// round-trip through the daemon.

const KEY = "archductor.prefs.v1";

export type ThemeMode = "dark" | "light";
export type Accent = "amber" | "blue" | "green" | "rose";
export type Density = "cozy" | "compact" | "comfortable";

// Swatch colours for the accent picker in Settings. These mirror the dark
// values in styles/theme/15-accent-density.css, which is what actually sets
// --lc-accent; this map only paints the preview dots. It must not be written
// to --lc-accent directly — that token is theme-aware (light mode needs a
// darker accent to stay readable) and a flat inline value defeats that.
export const ACCENT_HEX: Record<Accent, string> = {
  amber: "#d9a441",
  blue: "#7aa2f7",
  green: "#5fb98a",
  rose: "#e5676b",
};

export interface Prefs {
  // Provider + model a newly created chat is seeded with.
  defaultProvider: string;
  defaultModel: string;
  // Appearance (restored from the GTK theme/accent/density controls).
  theme: ThemeMode;
  accent: Accent;
  density: Density;
  // Persisted layout state so the app restores where you left off.
  sidebarCollapsed: boolean;
  activePresetId: string;
  // Machine-local keyboard overrides, e.g. "palette=ctrl+p; focus=ctrl+j".
  keybindings: string;
  /**
   * Workspaces pinned to the top of the sidebar. A view preference, not
   * workspace state, so it lives here rather than in the daemon's database —
   * two people pointed at the same daemon should be able to pin differently.
   */
  pinnedWorkspaces: string[];
  /** Play a sound when a chat (main agent and every subagent) stops generating. */
  turnSound: boolean;
  /** …except for the chat on screen while the window is focused. */
  turnSoundSuppressWhenViewing: boolean;
}

const DEFAULTS: Prefs = {
  defaultProvider: "codex",
  defaultModel: firstModel("codex"),
  theme: "dark",
  accent: "blue",
  density: "cozy",
  sidebarCollapsed: false,
  activePresetId: "code",
  keybindings: "",
  pinnedWorkspaces: [],
  turnSound: true,
  turnSoundSuppressWhenViewing: false,
};

function persistedPrefs(prefs: Prefs) {
  return {
    defaultProvider: prefs.defaultProvider,
    defaultModel: prefs.defaultModel,
    sidebarCollapsed: prefs.sidebarCollapsed,
    activePresetId: prefs.activePresetId,
    keybindings: prefs.keybindings,
    pinnedWorkspaces: prefs.pinnedWorkspaces,
    turnSound: prefs.turnSound,
    turnSoundSuppressWhenViewing: prefs.turnSoundSuppressWhenViewing,
  };
}

function load(): Prefs {
  try {
    const raw = typeof localStorage !== "undefined" ? localStorage.getItem(KEY) : null;
    const parsed = raw ? (JSON.parse(raw) as Partial<Prefs>) : {};
    const merged: Prefs = {
      ...DEFAULTS,
      ...parsed,
    };
    // Drop only the stale model/provider if the model list changed between
    // versions; keep appearance prefs intact.
    if (!MODELS[merged.defaultProvider]?.includes(merged.defaultModel)) {
      merged.defaultProvider = DEFAULTS.defaultProvider;
      merged.defaultModel = DEFAULTS.defaultModel;
    }
    if (typeof localStorage !== "undefined") {
      localStorage.setItem(KEY, JSON.stringify(persistedPrefs(merged)));
    }
    return merged;
  } catch {
    return { ...DEFAULTS };
  }
}

const [state, setState] = createStore<Prefs>(load());

function persist() {
  try {
    if (typeof localStorage === "undefined") return;
    localStorage.setItem(
      KEY,
      JSON.stringify(persistedPrefs(state)),
    );
  } catch {
    // best-effort; a private-mode / quota failure just means it won't persist
  }
}

export const prefsStore = {
  state,

  isPinned(workspace: string): boolean {
    return state.pinnedWorkspaces.includes(workspace);
  },

  togglePinned(workspace: string) {
    const pinned = state.pinnedWorkspaces.includes(workspace)
      ? state.pinnedWorkspaces.filter((name) => name !== workspace)
      : [...state.pinnedWorkspaces, workspace];
    setState("pinnedWorkspaces", pinned);
    persist();
  },

  /** Set the default model for new chats. Provider is derived from the model. */
  setDefaultModel(model: string) {
    const provider = providerForModel(model) ?? state.defaultProvider;
    setState({ defaultProvider: provider, defaultModel: model });
    persist();
  },

  setTheme(theme: ThemeMode) {
    setState("theme", theme);
    persist();
  },

  setAccent(accent: Accent) {
    setState("accent", accent);
    persist();
  },

  setDensity(density: Density) {
    setState("density", density);
    persist();
  },

  setSidebarCollapsed(collapsed: boolean) {
    setState("sidebarCollapsed", collapsed);
    persist();
  },

  setActivePresetId(activePresetId: string) {
    setState("activePresetId", activePresetId);
    persist();
  },

  setTurnSound(turnSound: boolean) {
    setState("turnSound", turnSound);
    persist();
  },

  setTurnSoundSuppressWhenViewing(suppress: boolean) {
    setState("turnSoundSuppressWhenViewing", suppress);
    persist();
  },

  setKeybindings(keybindings: string) {
    setState("keybindings", keybindings);
    persist();
  },

  /** The model a new chat on `provider` should start with. Falls back to the
   *  provider's first model so every new chat has a concrete model. */
  seedModelFor(provider: string): string {
    if (provider === state.defaultProvider && MODELS[provider]?.includes(state.defaultModel)) {
      return state.defaultModel;
    }
    return firstModel(provider);
  },

  chatProviders: CHAT_PROVIDERS,
};
