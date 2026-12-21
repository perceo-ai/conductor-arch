import { createStore, reconcile } from "solid-js/store";
import { CHAT_PROVIDERS, MODELS, firstModel, providerForModel } from "@/lib/models";

// Renderer-local user preferences, persisted to localStorage. Kept out of the
// archcar TOML settings on purpose: these are per-machine UI defaults (which
// model a brand-new chat starts on), not project config, so they don't need to
// round-trip through the daemon.

const KEY = "archductor.prefs.v1";

export type ThemeMode = "dark" | "light";
export type Accent = "amber" | "blue" | "green" | "rose";
export type Density = "cozy" | "compact" | "comfortable";

// Real hex for each accent so we can drive the global --lc-accent token, not
// just the scoped .lc-accent-* class rules already in theme.css.
export const ACCENT_HEX: Record<Accent, string> = {
  amber: "#c39b50",
  blue: "#5b8def",
  green: "#3fb27f",
  rose: "#e0567b",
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
  // Machine-local keyboard overrides, e.g. "palette=ctrl+p; focus=ctrl+j".
  keybindings: string;
  /**
   * Workspaces pinned to the top of the sidebar. A view preference, not
   * workspace state, so it lives here rather than in the daemon's database —
   * two people pointed at the same daemon should be able to pin differently.
   */
  pinnedWorkspaces: string[];
  /**
   * The layout preset each workspace was last seen on, keyed by workspace
   * name. Opening a workspace restores its entry; a workspace with no entry
   * opens on the default layout (the project default, else Code). Machine-local
   * like the rest of this file: layouts themselves are shared through the
   * daemon, but which one you happen to be looking at is per client.
   */
  presetByWorkspace: Record<string, string>;
  /** Play a sound when a chat (main agent and every subagent) stops generating. */
  turnSound: boolean;
  /** …except for the chat on screen while the window is focused. */
  turnSoundSuppressWhenViewing: boolean;
}

const DEFAULTS: Prefs = {
  defaultProvider: "codex",
  defaultModel: firstModel("codex"),
  theme: "dark",
  accent: "amber",
  density: "cozy",
  sidebarCollapsed: false,
  keybindings: "",
  pinnedWorkspaces: [],
  presetByWorkspace: {},
  turnSound: true,
  turnSoundSuppressWhenViewing: false,
};

function persistedPrefs(prefs: Prefs) {
  return {
    defaultProvider: prefs.defaultProvider,
    defaultModel: prefs.defaultModel,
    sidebarCollapsed: prefs.sidebarCollapsed,
    keybindings: prefs.keybindings,
    pinnedWorkspaces: prefs.pinnedWorkspaces,
    presetByWorkspace: prefs.presetByWorkspace,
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

  /** The layout preset `workspace` was last seen on, if it has been seen. */
  workspacePreset(workspace: string): string | undefined {
    return state.presetByWorkspace[workspace];
  },

  setWorkspacePreset(workspace: string, presetId: string) {
    if (state.presetByWorkspace[workspace] === presetId) return;
    setState("presetByWorkspace", { ...state.presetByWorkspace, [workspace]: presetId });
    persist();
  },

  /**
   * Follow a workspace rename. The map is keyed by name, so without this the
   * renamed workspace would open on the default layout and the old key would
   * linger for a workspace that no longer exists.
   */
  renameWorkspacePreset(from: string, to: string) {
    if (!(from in state.presetByWorkspace)) return;
    const { [from]: presetId, ...rest } = state.presetByWorkspace;
    // `reconcile`, not a plain object: passing an object to a store setter
    // *merges* its keys, so the old workspace's entry would survive the rename
    // and linger for a workspace that no longer exists.
    setState("presetByWorkspace", reconcile({ ...rest, [to]: presetId }));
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
