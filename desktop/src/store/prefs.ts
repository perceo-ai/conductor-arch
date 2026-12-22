import { createStore, reconcile } from "solid-js/store";
import { CHAT_PROVIDERS, MODELS, firstModel, providerForModel } from "@/lib/models";

// Renderer-local user preferences, persisted to localStorage. Kept out of the
// archcar TOML settings on purpose: these are per-machine UI defaults (which
// model a brand-new chat starts on), not project config, so they don't need to
// round-trip through the daemon.

const KEY = "archductor.prefs.v1";

/** `presetByWorkspace` key: scoped by daemon realm, not workspace name alone —
 *  two daemons can each have a workspace named `alpha` with independent
 *  layout choices, same as the tab/draft persistence already scoped by
 *  nav.tabRealm(). The realm is passed in rather than read from nav so this
 *  file stays free of store imports. */
function presetKey(realm: string, workspace: string): string {
  return `${realm}:${workspace}`;
}

/**
 * nav's UNASSIGNED_REALM, as a literal for the same no-store-imports reason as
 * presetKey. A pick recorded under it is provisional: startup either corrects
 * it to the real realm in this session (migratePresetRealm) or a declared
 * switch leaves it behind. So it is never persisted, like the in-memory draft
 * stashes. Persisted, a leftover would be re-homed by the *next* launch's
 * correction into whichever daemon is active then, overwriting that daemon's
 * own choice for a workspace of the same name.
 */
const PROVISIONAL_REALM = "__unassigned__";
const PROVISIONAL_PREFIX = `${PROVISIONAL_REALM}:`;

function withoutProvisional(presets: Record<string, string>): Record<string, string> {
  return Object.fromEntries(
    Object.entries(presets).filter(([key]) => !key.startsWith(PROVISIONAL_PREFIX)),
  );
}

export type ThemeMode = "dark" | "light";
export type Accent = "champagne" | "ivory" | "sage" | "steel" | "mauve";
export type Density = "cozy" | "compact" | "comfortable";

// Swatch colours for the accent picker in Settings. These mirror the dark
// values in styles/theme/15-accent-density.css, which is what actually sets
// --lc-accent; this map only paints the preview dots. It must not be written
// to --lc-accent directly — that token is theme-aware (light mode needs a
// darker accent to stay readable) and a flat inline value defeats that.
//
// Declaration order is the order the swatches appear in Settings.
export const ACCENT_HEX: Record<Accent, string> = {
  champagne: "#cdb88f",
  ivory: "#e8e4da",
  sage: "#a3bba8",
  steel: "#97a9c6",
  mauve: "#bba3c6",
};

export const ACCENT_NAMES = Object.keys(ACCENT_HEX) as Accent[];

export function isAccent(value: unknown): value is Accent {
  return typeof value === "string" && value in ACCENT_HEX;
}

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
   * The layout preset each workspace was last seen on, keyed by
   * `realm:workspace` (see presetKey) — a workspace name only means something
   * on the daemon it came from. Opening a workspace restores its entry; a workspace with no entry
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
  accent: "champagne",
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
    presetByWorkspace: withoutProvisional(prefs.presetByWorkspace),
    turnSound: prefs.turnSound,
    turnSoundSuppressWhenViewing: prefs.turnSoundSuppressWhenViewing,
  };
}

/**
 * Entries written before per-daemon scoping are keyed by bare workspace name.
 * Workspace names can never contain ':' (validate_workspace_name in
 * crates/core/src/workspace.rs), so an unscoped key is unambiguous. Assume it
 * was chosen on this machine's local daemon — the common case — rather than
 * silently losing every remembered layout on upgrade.
 */
function migratePresetByWorkspace(raw: Record<string, string>): Record<string, string> {
  const migrated: Record<string, string> = {};
  for (const [key, presetId] of Object.entries(raw)) {
    migrated[key.includes(":") ? key : presetKey("local", key)] = presetId;
  }
  return migrated;
}

function load(): Prefs {
  try {
    const raw = typeof localStorage !== "undefined" ? localStorage.getItem(KEY) : null;
    const parsed = raw ? (JSON.parse(raw) as Partial<Prefs>) : {};
    const merged: Prefs = {
      ...DEFAULTS,
      ...parsed,
    };
    // Dropping provisional keys on read too covers anything an older build
    // wrote before they stopped being persisted.
    merged.presetByWorkspace = withoutProvisional(migratePresetByWorkspace(merged.presetByWorkspace));
    // Drop only the stale model/provider if the model list changed between
    // versions; keep appearance prefs intact.
    if (!MODELS[merged.defaultProvider]?.includes(merged.defaultModel)) {
      merged.defaultProvider = DEFAULTS.defaultProvider;
      merged.defaultModel = DEFAULTS.defaultModel;
    }
    // The accent set was replaced wholesale. A profile saved by an earlier
    // build still names one of blue/green/amber/rose, which no longer resolves
    // to a variant class — left alone it would leave <body> with no
    // lc-accent-* class at all and silently fall back to the stylesheet
    // default. Land those on the new default instead.
    if (!isAccent(merged.accent)) merged.accent = DEFAULTS.accent;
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

  /** The layout preset `workspace` on daemon `realm` was last seen on, if any. */
  workspacePreset(realm: string, workspace: string): string | undefined {
    return state.presetByWorkspace[presetKey(realm, workspace)];
  },

  setWorkspacePreset(realm: string, workspace: string, presetId: string) {
    const key = presetKey(realm, workspace);
    if (state.presetByWorkspace[key] === presetId) return;
    setState("presetByWorkspace", { ...state.presetByWorkspace, [key]: presetId });
    persist();
  },

  /**
   * Follow a workspace rename on daemon `realm`. The map is keyed by name, so
   * without this the renamed workspace would open on the default layout and
   * the old key would linger for a workspace that no longer exists.
   */
  renameWorkspacePreset(realm: string, from: string, to: string) {
    const fromKey = presetKey(realm, from);
    if (!(fromKey in state.presetByWorkspace)) return;
    const { [fromKey]: presetId, ...rest } = state.presetByWorkspace;
    // `reconcile`, not a plain object: passing an object to a store setter
    // *merges* its keys, so the old workspace's entry would survive the rename
    // and linger for a workspace that no longer exists.
    setState("presetByWorkspace", reconcile({ ...rest, [presetKey(realm, to)]: presetId }));
    persist();
  },

  /**
   * Re-home every entry recorded under realm `from` to realm `to`: the
   * presetByWorkspace counterpart of composerDrafts/editorDraftStash
   * migrateRealm, for a layout picked before startup learned the daemon's
   * identity. Not called from nav.ts directly (that would import prefs into
   * nav — see nav.onRealmCorrection); layoutPresets.ts, which imports both,
   * wires it up.
   */
  migratePresetRealm(from: string, to: string) {
    if (from === to) return;
    const prefix = `${from}:`;
    let moved = false;
    const next: Record<string, string> = {};
    for (const [key, presetId] of Object.entries(state.presetByWorkspace)) {
      if (!key.startsWith(prefix)) {
        // Kept unless a moved entry already claimed its key below.
        if (!(key in next)) next[key] = presetId;
        continue;
      }
      // The placeholder's entry wins over one already under `to`: it is the
      // choice made this session, the same as the draft migrations.
      next[`${to}:${key.slice(prefix.length)}`] = presetId;
      moved = true;
    }
    if (!moved) return;
    // `reconcile` for the same reason as renameWorkspacePreset: a plain object
    // would be merged, leaving the placeholder keys behind.
    setState("presetByWorkspace", reconcile(next));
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
