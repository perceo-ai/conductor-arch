import { createStore } from "solid-js/store";
import { send, sendToDaemon } from "@/bridge/client";
import {
  readTomlValue,
  tomlSectionBounds,
  writeTomlValue,
  type TomlValueKind,
} from "@/pages/settings/toml";
import { clientsStore } from "./clients";

export const COLOR_KEYS = [
  "background",
  "surface",
  "surface_raised",
  "surface_muted",
  "hover",
  "hover_soft",
  "border",
  "border_strong",
  "text",
  "text_strong",
  "text_muted",
  "accent",
  "accent_fg",
  "success",
  "warning",
  "danger",
] as const;

/**
 * The accent options Settings offers, in the order the swatches appear.
 *
 * The hex is the *dark* value, used to paint the swatch and nothing else. The
 * accent that actually renders comes from the `lc-accent-<name>` class, which
 * `applyAppearance` toggles from `accent_color` — that is the only form that
 * can differ between themes, and these five are 1.3-2.4:1 on white, so a flat
 * hex pinned inline would make light mode unreadable.
 *
 * Keep in sync with ACCENT_HEX in store/prefs.ts and the variant blocks in
 * styles/theme/15-accent-density.css (dark) and styles/polish/08-light.css
 * (light).
 */
export const ACCENT_PRESETS = [
  ["Champagne", "#cdb88f"],
  ["Ivory", "#e8e4da"],
  ["Sage", "#a3bba8"],
  ["Steel", "#97a9c6"],
  ["Mauve", "#bba3c6"],
] as const;

/** `accent_color` values that name a preset, lowercased. */
export const ACCENT_PRESET_NAMES = ACCENT_PRESETS.map(([label]) => label.toLowerCase());

export const HEX_COLOR = /^#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i;

/** `accent_color` holds either a hex color or a preset name such as "blue". */
function resolveAccentColor(value: string): string | undefined {
  if (HEX_COLOR.test(value)) return value.toLowerCase();
  return ACCENT_PRESETS.find(([label]) => label.toLowerCase() === value.trim().toLowerCase())?.[1];
}

export type AppearanceColorKey = (typeof COLOR_KEYS)[number];
export type AppearanceTheme = "system" | "dark" | "light";
export type AppearanceDensity = "compact" | "cozy" | "comfortable";

export interface Appearance {
  theme: AppearanceTheme;
  accentColor: string;
  density: AppearanceDensity;
  colors: Record<AppearanceColorKey, string>;
  uiFont: string;
  uiFontSize: number;
  codeFont: string;
  codeFontSize: number;
  terminalFont: string;
  terminalFontSize: number;
  terminalScrollback: number;
}

const DEFAULT_MONO = "Commit Mono, JetBrains Mono, SF Mono, Cascadia Mono, Menlo, monospace";

export const DEFAULT_APPEARANCE: Appearance = {
  theme: "system",
  accentColor: "Champagne",
  density: "compact",
  // Mirrors the token values in styles/polish/01-foundation.css and
  // styles/theme/01-tokens.css. These are only applied for keys the user has
  // explicitly set; they exist so the settings UI has something to show as the
  // current value, so they must not drift from the stylesheet.
  colors: {
    background: "#0f0f11",
    surface: "#161618",
    surface_raised: "#232327",
    surface_muted: "#161618",
    hover: "rgba(255, 255, 255, 0.05)",
    hover_soft: "rgba(255, 255, 255, 0.05)",
    border: "rgba(255, 255, 255, 0.08)",
    border_strong: "rgba(255, 255, 255, 0.14)",
    text: "#c9c9ce",
    text_strong: "#ededef",
    text_muted: "#9d9da6",
    accent: "#cdb88f",
    accent_fg: "#0b1020",
    success: "#5fb98a",
    warning: "#d9a441",
    danger: "#e5676b",
  },
  uiFont: "Mona Sans, Inter, SF Pro Text, Segoe UI, sans-serif",
  uiFontSize: 13,
  codeFont: DEFAULT_MONO,
  codeFontSize: 13,
  terminalFont: DEFAULT_MONO,
  terminalFontSize: 13,
  terminalScrollback: 5000,
};

const CSS_COLOR_TOKENS: Record<AppearanceColorKey, string> = {
  background: "--lc-bg",
  surface: "--lc-surface",
  surface_raised: "--lc-surface-raised",
  surface_muted: "--lc-surface-muted",
  hover: "--lc-hover",
  hover_soft: "--lc-hover-soft",
  border: "--lc-border",
  border_strong: "--lc-border-strong",
  text: "--lc-text",
  text_strong: "--lc-text-strong",
  text_muted: "--lc-text-muted",
  accent: "--lc-accent",
  accent_fg: "--lc-accent-fg",
  success: "--lc-success",
  warning: "--lc-warning",
  danger: "--lc-danger",
};

const CSS_COLOR_ALIASES: Partial<Record<AppearanceColorKey, readonly string[]>> = {
  surface: ["--ui-panel"],
  surface_raised: ["--ui-panel-3"],
  // `--ui-panel-2` used to be aliased from `surface_muted`. It is now the main
  // content surface, which is *lighter* than both the panel and the muted
  // surface, so driving it from `surface_muted` inverted the ladder for anyone
  // with custom colours. There is no settings key for the content surface; it
  // follows the stylesheet.
  surface_muted: [],
  hover: ["--ui-panel-hover"],
  border: ["--ui-border"],
  border_strong: ["--ui-border-strong"],
  success: ["--lc-status-success"],
  warning: ["--lc-status-warning"],
  danger: ["--lc-status-danger"],
};

/**
 * Split `text` on `separator` wherever it is outside a TOML string, so the
 * `#` in `"#abcdef"` or a `,` inside a value is never mistaken for syntax.
 */
function splitOutsideStrings(text: string, separator: string): string[] {
  const parts: string[] = [];
  let quote: string | undefined;
  let from = 0;
  for (let index = 0; index < text.length; index += 1) {
    const char = text[index];
    if (quote) {
      if (char === "\\" && quote === '"') index += 1;
      else if (char === quote) quote = undefined;
    } else if (char === '"' || char === "'") {
      quote = char;
    } else if (char === separator) {
      parts.push(text.slice(from, index));
      from = index + 1;
    }
  }
  parts.push(text.slice(from));
  return parts;
}

/** The section's lines with comments removed. */
function sectionLines(source: string, section: string): string[] {
  const lines = source.split("\n");
  const bounds = tomlSectionBounds(lines, section);
  if (!bounds) return [];
  return lines.slice(bounds[0] + 1, bounds[1]).map((line) => splitOutsideStrings(line, "#")[0]);
}

/** `key = value` split at the first `=` outside a string, with the key unquoted. */
function assignment(entry: string): { key: string; value: string } | undefined {
  const [rawKey, ...rest] = splitOutsideStrings(entry, "=");
  if (rest.length === 0) return undefined;
  const key = rawKey.trim().replace(/^(["'])(.*)\1$/, "$2");
  return { key, value: rest.join("=").trim() };
}

/** Entries of a `colors = { ... }` inline table under `[customization.view]`, if any. */
function inlineColorsEntries(source: string): string[] | undefined {
  for (const line of sectionLines(source, "customization.view")) {
    const pair = assignment(line);
    if (pair?.key === "colors" && pair.value.startsWith("{")) {
      return splitOutsideStrings(pair.value.replace(/^\{|\}$/g, ""), ",");
    }
  }
  return undefined;
}

/**
 * `colors = { ... }` inside `[customization.view]` is valid TOML the daemon
 * keeps, but the line-based writer cannot edit it: it would add a second
 * `[customization.view.colors]` table, which the daemon then rejects.
 */
export function hasInlineColorsTable(source: string): boolean {
  return inlineColorsEntries(source) !== undefined;
}

/**
 * Whether the saved source sets `colors.accent` in any shape: the section
 * form, an inline table, or a quoted key, ignoring comments. The scalar
 * reader only sees the section form, so it cannot answer this on its own.
 */
function hasSavedAccent(source: string): boolean {
  const isAccent = (entry: string) => assignment(entry)?.key === "accent";
  return sectionLines(source, "customization.view.colors").some(isAccent)
    || (inlineColorsEntries(source)?.some(isAccent) ?? false);
}

function stringValue(toml: string, section: string, key: string, fallback: string): string {
  return readTomlValue(toml, section, key) || fallback;
}

function numberValue(toml: string, key: string, fallback: number): number {
  const value = Number.parseInt(readTomlValue(toml, "customization.view", key), 10);
  return Number.isFinite(value) ? value : fallback;
}

/**
 * `toml` is the document values are read from (usually the effective view).
 * `source` is what was actually saved; the daemon fills built-in colors into
 * the effective view, so only the source can say whether `colors.accent` was
 * set on purpose. It defaults to `toml` when the caller has one document.
 */
export function parseAppearance(toml: string, source: string = toml): Appearance {
  const rawTheme = readTomlValue(toml, "customization.view", "theme");
  const theme: AppearanceTheme = ["system", "dark", "light"].includes(rawTheme)
    ? (rawTheme as AppearanceTheme)
    : DEFAULT_APPEARANCE.theme;
  const rawDensity = readTomlValue(toml, "customization.view", "density");
  const density: AppearanceDensity = ["compact", "cozy", "comfortable"].includes(rawDensity)
    ? (rawDensity as AppearanceDensity)
    : DEFAULT_APPEARANCE.density;
  const colors = { ...DEFAULT_APPEARANCE.colors };
  for (const key of COLOR_KEYS) {
    colors[key] = stringValue(toml, "customization.view.colors", key, colors[key]);
  }
  // Read from the source, not the effective view: the daemon fills its own
  // built-in `accent_color` into the effective view of an untouched profile,
  // which would hide the default preset. Falls back to the default *preset
  // name*, not to a hex: the name is what selects the theme-aware variant
  // class, so an untouched profile gets the same accent in light mode that a
  // deliberately picked one does.
  const accentColor = readTomlValue(source, "customization.view", "accent_color")
    || (hasSavedAccent(source) ? colors.accent : DEFAULT_APPEARANCE.accentColor);
  // An explicit colors.accent wins; otherwise accent_color drives the token.
  if (!hasSavedAccent(source)) {
    const accent = resolveAccentColor(accentColor);
    if (accent) colors.accent = accent;
  }
  return {
    theme,
    accentColor,
    density,
    colors,
    uiFont: stringValue(toml, "customization.view", "ui_font", DEFAULT_APPEARANCE.uiFont),
    uiFontSize: numberValue(toml, "ui_font_size", DEFAULT_APPEARANCE.uiFontSize),
    codeFont: stringValue(toml, "customization.view", "code_font", DEFAULT_APPEARANCE.codeFont),
    codeFontSize: numberValue(toml, "code_font_size", DEFAULT_APPEARANCE.codeFontSize),
    terminalFont: stringValue(
      toml,
      "customization.view",
      "terminal_font",
      DEFAULT_APPEARANCE.terminalFont,
    ),
    terminalFontSize: numberValue(toml, "terminal_font_size", DEFAULT_APPEARANCE.terminalFontSize),
    terminalScrollback: numberValue(
      toml,
      "terminal_scrollback",
      DEFAULT_APPEARANCE.terminalScrollback,
    ),
  };
}

export function applyAppearance(
  appearance: Appearance,
  target: Document = document,
  colorScheme?: Pick<MediaQueryList, "matches">,
  explicitColors: readonly AppearanceColorKey[] = [],
): void {
  colorScheme ??= typeof window.matchMedia === "function"
    ? window.matchMedia("(prefers-color-scheme: dark)")
    : { matches: true };
  const dark = appearance.theme === "dark" || (appearance.theme === "system" && colorScheme.matches);
  target.body.classList.toggle("lc-theme-dark", dark);
  target.body.classList.toggle("lc-theme-light", !dark);
  target.body.classList.toggle("lc-custom-colors", true);
  for (const density of ["compact", "cozy", "comfortable"]) {
    target.body.classList.toggle(`lc-density-${density}`, appearance.density === density);
  }
  // The accent rides on a class, not an inline hex, so that light mode can
  // substitute its own darkened value. `accent_color` holding a preset name is
  // what selects the variant; a raw hex there is a deliberate override and
  // leaves every variant class off, so the stylesheet default applies and the
  // pinned `colors.accent` (if the user set one) does the work.
  const picked = appearance.accentColor.trim().toLowerCase();
  for (const name of ACCENT_PRESET_NAMES) {
    target.body.classList.toggle(`lc-accent-${name}`, picked === name);
  }
  const style = target.documentElement.style;
  const themeStyle = target.body.style;
  const explicit = new Set(explicitColors);
  // Only colours the user actually set in settings.toml are pinned inline.
  // Writing every key unconditionally (what this did before) meant the
  // stylesheet's own palette never rendered: the elevation ladder, the
  // translucent hairlines and the accent were all overridden by
  // DEFAULT_APPEARANCE on every boot, whether or not anyone had customised
  // anything. Keys left alone are removed so the cascade decides.
  for (const key of COLOR_KEYS) {
    const names = [CSS_COLOR_TOKENS[key], ...(CSS_COLOR_ALIASES[key] ?? [])];
    for (const name of names) {
      if (explicit.has(key)) {
        style.setProperty(name, appearance.colors[key]);
        themeStyle.setProperty(name, appearance.colors[key]);
      } else {
        style.removeProperty(name);
        themeStyle.removeProperty(name);
      }
    }
  }
  style.setProperty("--ui-font-sans", appearance.uiFont);
  style.setProperty("--ui-font-mono", appearance.codeFont);
  style.setProperty("--ui-text", `${appearance.uiFontSize}px`);
  style.setProperty("--code-size", `${appearance.codeFontSize}px`);
  style.setProperty("--terminal-font", appearance.terminalFont);
  style.setProperty("--terminal-font-size", `${appearance.terminalFontSize}px`);
}

export function terminalOptions(appearance: Appearance) {
  return {
    fontFamily: appearance.terminalFont,
    fontSize: appearance.terminalFontSize,
    scrollback: appearance.terminalScrollback,
    theme: {
      background: appearance.colors.background,
      foreground: appearance.colors.text,
    },
  };
}

const [state, setState] = createStore<Appearance & { loaded: boolean }>({
  ...DEFAULT_APPEARANCE,
  colors: { ...DEFAULT_APPEARANCE.colors },
  loaded: false,
});

let systemThemeQuery: MediaQueryList | undefined;
let systemThemeListener: (() => void) | undefined;
let explicitColorKeys: AppearanceColorKey[] = [];

function isDarkAppearance(
  appearance: Pick<Appearance, "theme">,
  colorScheme: Pick<MediaQueryList, "matches">,
): boolean {
  return appearance.theme === "dark" || (appearance.theme === "system" && colorScheme.matches);
}

function applyCurrent(): void {
  if (typeof document === "undefined" || typeof window === "undefined") return;
  systemThemeQuery ??= typeof window.matchMedia === "function"
    ? window.matchMedia("(prefers-color-scheme: dark)")
    : ({ matches: true, addEventListener: () => {} } as unknown as MediaQueryList);
  applyAppearance(state, document, systemThemeQuery, explicitColorKeys);
  if (!systemThemeListener) {
    systemThemeListener = () => {
      if (state.theme === "system") {
        applyAppearance(state, document, systemThemeQuery!, explicitColorKeys);
      }
    };
    systemThemeQuery.addEventListener?.("change", systemThemeListener);
  }
}

export const appearanceStore = {
  state,
  async refresh(): Promise<void> {
    const [response, source] = await Promise.all([
      send({ type: "get_settings" }),
      send({ type: "get_settings_source" }),
    ]);
    if (response.type !== "settings") return;
    explicitColorKeys = source.type === "settings_source"
      ? COLOR_KEYS.filter((key) => readTomlValue(
        source.toml,
        "customization.view.colors",
        key,
      ) !== "")
      : [];
    setState({
      ...parseAppearance(response.toml, source.type === "settings_source" ? source.toml : undefined),
      loaded: true,
    });
    applyCurrent();
  },
  apply: applyCurrent,
  resolvedTheme: (): "dark" | "light" => {
    const query = typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia("(prefers-color-scheme: dark)")
      : { matches: true };
    return isDarkAppearance(state, query) ? "dark" : "light";
  },
  terminalOptions: () => terminalOptions(state),
};

export interface AppearanceUpdate {
  section: "customization.view" | "customization.view.colors";
  key: string;
  value: string;
  kind?: TomlValueKind;
}

export async function updateGlobalAppearance(updates: AppearanceUpdate[]): Promise<void> {
  // Before the client list loads, selectedDaemon() reports this machine even
  // when a remote is configured; never guess which daemon owns the settings.
  if (!clientsStore.state.loaded) await clientsStore.ensureLoaded();
  if (!clientsStore.state.loaded) {
    throw new Error("Could not determine the selected daemon; appearance not saved");
  }
  // Read and save on the same daemon even if the selection switches in between.
  const daemon = clientsStore.selectedDaemon();
  const source = await sendToDaemon(daemon, { type: "get_settings_source" });
  if (source.type !== "settings_source") {
    throw new Error(source.type === "error" ? source.message : "Could not load app-shared settings");
  }
  const toml = updates.reduce(
    (current, update) =>
      writeTomlValue(current, update.section, update.key, update.value, update.kind ?? "string"),
    source.toml,
  );
  const saved = await sendToDaemon(daemon, { type: "save_settings", toml });
  if (saved.type !== "settings_saved") {
    throw new Error(saved.type === "error" ? saved.message : "Could not save app-shared settings");
  }
  await appearanceStore.refresh();
}
