// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from "vitest";

const send = vi.fn();
vi.mock("@/bridge/client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/bridge/client")>()),
  send,
}));
const selectedDaemon = vi.fn();
const ensureLoaded = vi.fn();
let loaded = true;
vi.mock("./clients", () => ({
  clientsStore: {
    get state() {
      return { loaded };
    },
    selectedDaemon,
    ensureLoaded,
  },
}));

const COMPLETE_TOML = `
[customization.view]
theme = "system"
accent_color = "#123456"
density = "comfortable"
ui_font = "Inter, sans-serif"
ui_font_size = 14
code_font = "JetBrains Mono, monospace"
code_font_size = 15
terminal_font = "Iosevka, monospace"
terminal_font_size = 16
terminal_scrollback = 9000

[customization.view.colors]
background = "#010101"
surface = "#020202"
surface_raised = "#030303"
surface_muted = "#040404"
hover = "#050505"
hover_soft = "#060606"
border = "#070707"
border_strong = "#080808"
text = "#090909"
text_strong = "#101010"
text_muted = "#111111"
accent = "#121212"
accent_fg = "#131313"
success = "#141414"
warning = "#151515"
danger = "#161616"
`;

describe("appearance projection", () => {
  beforeEach(() => {
    vi.resetModules();
    send.mockReset();
    selectedDaemon.mockReset();
    ensureLoaded.mockReset();
    loaded = true;
    document.body.className = "";
    document.documentElement.removeAttribute("style");
  });

  it("projects every supported color and font role into stable CSS tokens", async () => {
    const { applyAppearance, parseAppearance, COLOR_KEYS } = await import("./appearance");
    const appearance = parseAppearance(COMPLETE_TOML);
    // COMPLETE_TOML sets every colour explicitly, so every key is passed as
    // explicit here: this test covers the key -> token projection, while
    // "leaves colours the user has not set to the stylesheet" below covers
    // which keys get pinned at all.
    applyAppearance(
      appearance,
      document,
      { matches: true } as MediaQueryList,
      COLOR_KEYS,
    );

    const root = document.documentElement.style;
    expect(root.getPropertyValue("--lc-bg")).toBe("#010101");
    expect(root.getPropertyValue("--lc-surface")).toBe("#020202");
    expect(root.getPropertyValue("--lc-surface-raised")).toBe("#030303");
    expect(root.getPropertyValue("--lc-surface-muted")).toBe("#040404");
    expect(root.getPropertyValue("--lc-hover")).toBe("#050505");
    expect(root.getPropertyValue("--lc-hover-soft")).toBe("#060606");
    expect(root.getPropertyValue("--lc-border")).toBe("#070707");
    expect(root.getPropertyValue("--lc-border-strong")).toBe("#080808");
    expect(root.getPropertyValue("--lc-text")).toBe("#090909");
    expect(root.getPropertyValue("--lc-text-strong")).toBe("#101010");
    expect(root.getPropertyValue("--lc-text-muted")).toBe("#111111");
    expect(root.getPropertyValue("--lc-accent")).toBe("#121212");
    expect(root.getPropertyValue("--lc-accent-fg")).toBe("#131313");
    expect(root.getPropertyValue("--lc-success")).toBe("#141414");
    expect(root.getPropertyValue("--lc-warning")).toBe("#151515");
    expect(root.getPropertyValue("--lc-danger")).toBe("#161616");
    expect(root.getPropertyValue("--ui-panel")).toBe("#020202");
    // `--ui-panel-2` is the main content surface, which is lighter than both
    // the panel and the muted surface, so it is no longer driven from
    // `surface_muted` — that inverted the ladder for custom colours.
    expect(root.getPropertyValue("--ui-panel-2")).toBe("");
    expect(root.getPropertyValue("--ui-panel-3")).toBe("#030303");
    expect(root.getPropertyValue("--ui-panel-hover")).toBe("#050505");
    expect(root.getPropertyValue("--ui-border")).toBe("#070707");
    expect(root.getPropertyValue("--ui-border-strong")).toBe("#080808");
    expect(root.getPropertyValue("--lc-status-success")).toBe("#141414");
    expect(root.getPropertyValue("--lc-status-warning")).toBe("#151515");
    expect(root.getPropertyValue("--lc-status-danger")).toBe("#161616");
    expect(root.getPropertyValue("--ui-font-sans")).toBe("Inter, sans-serif");
    expect(root.getPropertyValue("--ui-font-mono")).toBe("JetBrains Mono, monospace");
    expect(root.getPropertyValue("--ui-text")).toBe("14px");
    expect(root.getPropertyValue("--code-size")).toBe("15px");
    expect(document.body.classList.contains("lc-custom-colors")).toBe(true);
    expect(document.body.classList.contains("lc-theme-dark")).toBe(true);
    expect(document.body.classList.contains("lc-density-comfortable")).toBe(true);
  });

  it("leaves colours the user has not set to the stylesheet", async () => {
    const { applyAppearance, parseAppearance } = await import("./appearance");
    // Only `danger` is named, so only `danger` may be pinned. Writing every
    // key inline (what this did before) meant DEFAULT_APPEARANCE overrode the
    // stylesheet's whole palette on every boot, whether or not anyone had
    // customised anything — the elevation ladder, the translucent hairlines
    // and the accent never rendered.
    const appearance = parseAppearance(
      '[customization.view.colors]\ndanger = "#161616"\n',
    );
    applyAppearance(appearance, document, { matches: true } as MediaQueryList, [
      "danger",
    ]);

    const root = document.documentElement.style;
    expect(root.getPropertyValue("--lc-danger")).toBe("#161616");
    expect(root.getPropertyValue("--lc-status-danger")).toBe("#161616");
    for (const token of ["--lc-bg", "--lc-surface", "--lc-text", "--lc-accent", "--ui-panel"]) {
      expect(root.getPropertyValue(token)).toBe("");
    }
  });

  it("stops pinning a colour once the user removes it from settings", async () => {
    const { applyAppearance, parseAppearance } = await import("./appearance");
    const toml = '[customization.view.colors]\naccent = "#121212"\n';
    applyAppearance(parseAppearance(toml), document, { matches: true } as MediaQueryList, [
      "accent",
    ]);
    expect(document.documentElement.style.getPropertyValue("--lc-accent")).toBe("#121212");

    // Re-applying with the key no longer explicit must clear it, not leave the
    // previous inline value stranded on the element.
    applyAppearance(parseAppearance("[scripts]\n"), document, { matches: true } as MediaQueryList, []);
    expect(document.documentElement.style.getPropertyValue("--lc-accent")).toBe("");
    expect(document.body.style.getPropertyValue("--lc-accent")).toBe("");
  });

  it("uses safe defaults when effective TOML omits appearance", async () => {
    const { DEFAULT_APPEARANCE, parseAppearance } = await import("./appearance");
    expect(parseAppearance("[scripts]\nrun = \"pnpm dev\"\n")).toEqual(DEFAULT_APPEARANCE);
  });

  it("resolves explicit and system theme modes without changing the saved mode", async () => {
    const { applyAppearance, parseAppearance } = await import("./appearance");
    const light = parseAppearance('[customization.view]\ntheme = "light"\n');
    applyAppearance(light, document, { matches: true } as MediaQueryList);
    expect(document.body.classList.contains("lc-theme-light")).toBe(true);

    const system = parseAppearance('[customization.view]\ntheme = "system"\n');
    applyAppearance(system, document, { matches: false } as MediaQueryList);
    expect(system.theme).toBe("system");
    expect(document.body.classList.contains("lc-theme-light")).toBe(true);
  });

  it("puts explicit runtime colors on the theme element so light tokens cannot shadow them", async () => {
    const { applyAppearance, parseAppearance } = await import("./appearance");
    const light = parseAppearance(`
[customization.view]
theme = "light"
[customization.view.colors]
background = "#abcdef"
surface = "#fedcba"
`);

    applyAppearance(light, document, { matches: false } as MediaQueryList, ["background", "surface"]);

    expect(document.body.style.getPropertyValue("--lc-bg")).toBe("#abcdef");
    expect(document.body.style.getPropertyValue("--lc-surface")).toBe("#fedcba");
    expect(document.body.style.getPropertyValue("--ui-panel")).toBe("#fedcba");
  });

  it("derives xterm options from the same effective settings", async () => {
    const { terminalOptions, parseAppearance } = await import("./appearance");
    expect(terminalOptions(parseAppearance(COMPLETE_TOML))).toEqual({
      fontFamily: "Iosevka, monospace",
      fontSize: 16,
      scrollback: 9000,
      theme: { background: "#010101", foreground: "#090909" },
    });
  });

  it("refreshes from global effective settings and applies them", async () => {
    send.mockImplementation((req: { type: string }) =>
      Promise.resolve(
        req.type === "get_settings_source"
          ? { type: "settings_source", scope: "global", toml: COMPLETE_TOML }
          : { type: "settings", scope: "global", toml: COMPLETE_TOML },
      )
    );
    const { appearanceStore } = await import("./appearance");

    await appearanceStore.refresh();

    expect(send).toHaveBeenCalledWith({ type: "get_settings" });
    expect(appearanceStore.state.uiFont).toBe("Inter, sans-serif");
    // COMPLETE_TOML names danger explicitly, so it is pinned inline.
    expect(document.documentElement.style.getPropertyValue("--lc-danger")).toBe("#161616");
  });

  it("resolves a saved accent_color when no explicit colors.accent exists", async () => {
    const { ACCENT_PRESETS, parseAppearance } = await import("./appearance");
    expect(parseAppearance('[customization.view]\naccent_color = "#abcdef"\n').colors.accent).toBe("#abcdef");
    const champagne = ACCENT_PRESETS.find(([label]) => label === "Champagne")![1];
    expect(parseAppearance('[customization.view]\naccent_color = "champagne"\n').colors.accent).toBe(champagne);
    expect(parseAppearance(`[customization.view]
accent_color = "#abcdef"

[customization.view.colors]
accent = "#111111"
`).colors.accent).toBe("#111111");
  });

  it("reads a saved accent_color that carries a trailing TOML comment", async () => {
    const { parseAppearance } = await import("./appearance");
    expect(parseAppearance('[customization.view]\naccent_color = "Sage" # preferred\n').accentColor).toBe("Sage");
  });

  it("saves global appearance to the daemon it read from even if the selection switches mid-flight", async () => {
    const stores: Record<string, string> = {
      A: '[customization.view]\ntheme = "dark"\n',
      B: '[customization.view]\ntheme = "light"\n',
    };
    let active = "A";
    const handle = async (daemonId: string, request: { type: string; toml?: string }) => {
      if (request.type === "get_settings_source") {
        const toml = stores[daemonId];
        active = "B";
        return { type: "settings_source", scope: "global", layer: "global", toml };
      }
      if (request.type === "save_settings") {
        stores[daemonId] = request.toml!;
        return { type: "settings_saved", scope: "global", layer: "global" };
      }
      if (request.type === "get_settings") return { type: "settings", scope: "global", toml: stores[daemonId] };
      return { type: "ack" };
    };
    window.archductor = {
      request: vi.fn((request) => handle(active, request)),
      requestClient: vi.fn((clientId, request) => handle(clientId ?? "local", request)),
    } as unknown as typeof window.archductor;
    send.mockImplementation((request) => window.archductor.request(request));
    selectedDaemon.mockReturnValue({ kind: "client", clientId: "A" });
    const { updateGlobalAppearance } = await import("./appearance");

    await updateGlobalAppearance([{ section: "customization.view", key: "ui_font", value: "Georgia, serif" }]);

    expect(stores).toEqual({
      A: '[customization.view]\ntheme = "dark"\nui_font = "Georgia, serif"\n',
      B: '[customization.view]\ntheme = "light"\n',
    });
  });

  it("applies a saved accent_color through refresh even though effective settings carry a default accent", async () => {
    send.mockImplementation(async (request: { type: string }) => {
      if (request.type === "get_settings") {
        const effective = COMPLETE_TOML
          .replace('accent_color = "#123456"', 'accent_color = "champagne"')
          .replace('accent = "#121212"', 'accent = "#5b9dff"');
        return { type: "settings", scope: "global", toml: effective };
      }
      if (request.type === "get_settings_source") {
        return { type: "settings_source", scope: "global", layer: "global", toml: '[customization.view]\naccent_color = "champagne"\n' };
      }
      return { type: "ack" };
    });
    const { ACCENT_PRESETS, appearanceStore } = await import("./appearance");

    await appearanceStore.refresh();

    expect(appearanceStore.state.colors.accent).toBe(ACCENT_PRESETS.find(([label]) => label === "Champagne")![1]);
  });

  it("waits for the client list before pinning a global appearance save", async () => {
    loaded = false;
    selectedDaemon.mockReturnValue({ kind: "local" });
    ensureLoaded.mockImplementation(async () => {
      loaded = true;
      selectedDaemon.mockReturnValue({ kind: "client", clientId: "R" });
    });
    const targets: (string | null)[] = [];
    window.archductor = {
      request: vi.fn(async () => ({ type: "error", message: "unpinned request" })),
      requestClient: vi.fn(async (clientId: string | null, request: { type: string }) => {
        targets.push(clientId);
        if (request.type === "get_settings_source") {
          return { type: "settings_source", scope: "global", layer: "global", toml: "" };
        }
        return { type: "settings_saved", scope: "global", layer: "global" };
      }),
    } as unknown as typeof window.archductor;
    send.mockResolvedValue({ type: "ack" });
    const { updateGlobalAppearance } = await import("./appearance");

    await updateGlobalAppearance([{ section: "customization.view", key: "theme", value: "light" }]);

    expect(targets).toEqual(["R", "R"]);
    expect(ensureLoaded).toHaveBeenCalled();
  });

  it("refuses a global appearance save when the client list cannot be loaded", async () => {
    loaded = false;
    selectedDaemon.mockReturnValue({ kind: "local" });
    ensureLoaded.mockResolvedValue(undefined);
    window.archductor = {
      request: vi.fn(),
      requestClient: vi.fn(),
    } as unknown as typeof window.archductor;
    const { updateGlobalAppearance } = await import("./appearance");

    await expect(
      updateGlobalAppearance([{ section: "customization.view", key: "theme", value: "light" }]),
    ).rejects.toThrow();
    expect(window.archductor.request).not.toHaveBeenCalled();
    expect(window.archductor.requestClient).not.toHaveBeenCalled();
  });

  describe("saved accent through refresh", () => {
    async function refreshWith(effectiveAccentColor: string, effectiveAccent: string, source: string) {
      send.mockImplementation(async (request: { type: string }) => {
        if (request.type === "get_settings") {
          const effective = COMPLETE_TOML
            .replace('accent_color = "#123456"', `accent_color = "${effectiveAccentColor}"`)
            .replace('accent = "#121212"', `accent = "${effectiveAccent}"`);
          return { type: "settings", scope: "global", toml: effective };
        }
        if (request.type === "get_settings_source") {
          return { type: "settings_source", scope: "global", layer: "global", toml: source };
        }
        return { type: "ack" };
      });
      const { appearanceStore } = await import("./appearance");
      await appearanceStore.refresh();
      return appearanceStore.state.colors.accent;
    }

    it.each([
      ["section form", '[customization.view]\n\n[customization.view.colors]\naccent = "#abcdef"\n'],
      ["inline table", '[customization.view]\ncolors = { accent = "#abcdef" }\n'],
      ["quoted key in an inline table", '[customization.view]\ncolors = { "accent" = "#abcdef" }\n'],
      ["quoted inline table key", '[customization.view]\n"colors" = { surface = "#222222", \'accent\' = "#abcdef" }\n'],
    ])("keeps a saved accent in %s instead of the accent_color default", async (_shape, source) => {
      expect(await refreshWith("#5b9dff", "#abcdef", source)).toBe("#abcdef");
    });

    it.each([
      ["a commented-out inline table in the colors section", '[customization.view]\naccent_color = "champagne"\n\n[customization.view.colors]\n# colors = { accent = "#abcdef" }\n'],
      ["a commented-out inline table in the view section", '[customization.view]\naccent_color = "champagne"\n# colors = { accent = "#abcdef" }\n'],
      ["a trailing comment after an inline table", '[customization.view]\naccent_color = "champagne"\ncolors = { surface = "#222222" } # was { accent = "#abcdef" }\n'],
      ["a trailing comment after a section-form color", '[customization.view]\naccent_color = "champagne"\n\n[customization.view.colors]\nsurface = "#222222" # was { accent = "#abcdef" }\n'],
    ])("ignores %s and falls back to accent_color", async (_shape, source) => {
      const { ACCENT_PRESETS } = await import("./appearance");
      expect(await refreshWith("champagne", "#5b9dff", source)).toBe(ACCENT_PRESETS.find(([label]) => label === "Champagne")![1]);
    });

    it.each([
      ["an inline table with a trailing comment", '[customization.view]\ncolors = { accent = "#abcdef" } # saved here\n'],
      ["a section-form accent with a trailing comment", '[customization.view.colors]\naccent = "#abcdef" # saved here\n'],
    ])("still keeps a saved accent in %s", async (_shape, source) => {
      expect(await refreshWith("#5b9dff", "#abcdef", source)).toBe("#abcdef");
    });

    it("falls back to accent_color when no accent was saved in any form", async () => {
      const { ACCENT_PRESETS } = await import("./appearance");
      const source = '[customization.view]\naccent_color = "champagne"\ncolors = { surface = "#222222" }\n';
      expect(await refreshWith("champagne", "#5b9dff", source)).toBe(ACCENT_PRESETS.find(([label]) => label === "Champagne")![1]);
    });

    // The daemon fills its own `accent_color = "#5b9dff"` into the effective
    // view of an untouched profile. That is not a choice, so it must not stop
    // the default preset from being the one Settings and the palette call
    // current.
    it("treats an untouched profile as the default preset, not the daemon's built-in accent_color", async () => {
      const { ACCENT_PRESETS, appearanceStore } = await import("./appearance");
      expect(await refreshWith("#5b9dff", "#5b9dff", "")).toBe(ACCENT_PRESETS.find(([label]) => label === "Champagne")![1]);
      expect(appearanceStore.state.accentColor).toBe("Champagne");
      expect(document.body.classList.contains("lc-accent-champagne")).toBe(true);
    });

    it("still honours a saved hex accent_color over the default preset", async () => {
      const { appearanceStore } = await import("./appearance");
      const source = '[customization.view]\naccent_color = "#abcdef"\n';
      expect(await refreshWith("#abcdef", "#5b9dff", source)).toBe("#abcdef");
      expect(appearanceStore.state.accentColor).toBe("#abcdef");
    });
  });

  it("detects an inline colors table only when it is real TOML, not a comment", async () => {
    const { hasInlineColorsTable } = await import("./appearance");
    expect(hasInlineColorsTable('[customization.view]\ncolors = { accent = "#abcdef" }\n')).toBe(true);
    expect(hasInlineColorsTable('[customization.view]\n\'colors\' = { accent = "#abcdef" } # note\n')).toBe(true);
    expect(hasInlineColorsTable('[customization.view]\n# colors = { accent = "#abcdef" }\n')).toBe(false);
    expect(hasInlineColorsTable('[customization.view]\ntheme = "dark" # colors = { accent = "#abcdef" }\n')).toBe(false);
  });
});
