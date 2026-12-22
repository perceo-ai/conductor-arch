// @vitest-environment node
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

/**
 * Guards the text colour on accent-filled controls.
 *
 * The palette pass filled the primary controls — Send, `.ui-button-primary`,
 * the dashboard CTA, the setup modal's action — with `--lc-accent`, but left
 * their label at `--fg-label` (#9d9da6, the secondary-text step). Light grey on
 * a mid-tone accent measures **1.07:1**: the round Send button rendered as an
 * empty blue circle, and nothing in the repo caught it. `tsc` cannot see CSS,
 * the vitest suite does no layout, and the value is legal CSS that resolves —
 * it is only wrong perceptually.
 *
 * Two invariants cover it:
 *
 * 1. A rule that fills a surface with the accent and also names a text colour
 *    must name `--lc-accent-fg`. That token exists precisely so the four accent
 *    variants can each carry their own readable foreground; before this fix
 *    nothing in the stylesheet read it.
 * 2. Every accent / accent-fg pair the themes define must clear 4.5:1, at rest
 *    and on the hover mix, in both themes.
 *
 * Washes (`color-mix(... N%, transparent)`) are not fills — text on those sits
 * on the surface underneath, so they are excluded from (1).
 */

const STYLES = __dirname;

/** Stylesheets in `base.css` import order, comments stripped. */
function orderedCss(): Array<{ file: string; css: string }> {
  const base = readFileSync(join(STYLES, "base.css"), "utf8");
  return [...base.matchAll(/@import\s+"\.\/([^"]+)"/g)].map((match) => ({
    file: match[1],
    css: readFileSync(join(STYLES, match[1]), "utf8").replace(/\/\*[\s\S]*?\*\//g, ""),
  }));
}

/** `selector { ... }` blocks, flat — these stylesheets nest only in media queries. */
function blocks(css: string): Array<{ selector: string; body: string }> {
  return [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)].map((m) => ({
    selector: m[1].trim(),
    body: m[2],
  }));
}

/**
 * An accent *fill*: a background the text actually sits on top of the accent
 * for. That is the bare token, or a mix in which the accent is the majority.
 *
 * Two other shapes use the token in a background and are not fills:
 *   - washes, which blend it into `transparent` — text reads against the
 *     surface underneath;
 *   - tints, a minority share mixed into an opaque surface (`.layout-edit-bar`
 *     at 10%, `.keyboard-hint` at 18%), which stay panel-coloured with a faint
 *     cast and so keep the ordinary text ramp. Putting accent-fg on those would
 *     paint near-black text on a dark panel.
 */
function fillsWithAccent(body: string): boolean {
  const bg = body.match(/(?:^|[;\s])background(?:-color)?:\s*([^;]+)/);
  if (!bg) return false;
  const value = bg[1].trim();
  if (!value.includes("--lc-accent")) return false;
  if (/transparent/.test(value)) return false;
  const share = value.match(/--lc-accent[^)]*\)?\s*(\d+)%/);
  return share ? Number(share[1]) >= 50 : true;
}

function srgb(channel: number): number {
  const v = channel / 255;
  return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
}

function luminance(hex: string): number {
  const h = hex.replace("#", "");
  const [r, g, b] = [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16));
  return 0.2126 * srgb(r) + 0.7152 * srgb(g) + 0.0722 * srgb(b);
}

function contrast(a: string, b: string): number {
  const [l1, l2] = [luminance(a), luminance(b)];
  return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
}

/** `color-mix(in srgb, <a> <pct>%, <b>)`, which is how the hover fills are built. */
function mix(a: string, b: string, percentA: number): string {
  const channels = (hex: string) =>
    [0, 2, 4].map((i) => parseInt(hex.replace("#", "").slice(i, i + 2), 16));
  const [ca, cb] = [channels(a), channels(b)];
  return `#${ca
    .map((v, i) => Math.round(v * percentA + cb[i] * (1 - percentA)).toString(16).padStart(2, "0"))
    .join("")}`;
}

describe("accent-filled controls", () => {
  it("name --lc-accent-fg as their text colour, never a grey step", () => {
    const offenders: string[] = [];
    for (const { file, css } of orderedCss()) {
      for (const { selector, body } of blocks(css)) {
        if (!fillsWithAccent(body)) continue;
        const color = body.match(/(?:^|[;\s])color:\s*([^;]+)/);
        if (!color) continue; // inherits, or set by a sibling rule
        const value = color[1].trim();
        if (value !== "var(--lc-accent-fg)") {
          offenders.push(`${file}: ${selector} -> color: ${value}`);
        }
      }
    }
    expect(offenders).toEqual([]);
  });

  it("is the only thing --lc-accent-fg is for, so some rule must read it", () => {
    const readers = orderedCss().filter(({ css }) => css.includes("var(--lc-accent-fg)"));
    expect(readers.length).toBeGreaterThan(0);
  });
});

/**
 * Accent / foreground pairs, per theme and variant, as the token blocks define
 * them. Dark's hover fill mixes 88% accent into `--el-4` (#242424); light's
 * resting rule wins over the dark hover rule on specificity, so its fill does
 * not move.
 */
const PAIRS = {
  dark: {
    el4: "#242424",
    variants: {
      champagne: ["#cdb88f", "#0b1020"],
      ivory: ["#e8e4da", "#0b1020"],
      sage: ["#a3bba8", "#0b1020"],
      steel: ["#97a9c6", "#0b1020"],
      mauve: ["#bba3c6", "#0b1020"],
    },
  },
  light: {
    el4: null,
    variants: {
      champagne: ["#7d6638", "#ffffff"],
      ivory: ["#746748", "#ffffff"],
      sage: ["#527058", "#ffffff"],
      steel: ["#506a92", "#ffffff"],
      mauve: ["#805a91", "#ffffff"],
    },
  },
} as const;

/** The default accent, which three separate places have to agree on. */
const DEFAULT_ACCENT = "champagne";

describe("accent foreground contrast", () => {
  for (const [theme, { el4, variants }] of Object.entries(PAIRS)) {
    for (const [name, [accent, fg]] of Object.entries(variants)) {
      it(`${theme}/${name} clears 4.5:1 at rest and on hover`, () => {
        expect(contrast(fg, accent)).toBeGreaterThanOrEqual(4.5);
        if (el4) expect(contrast(fg, mix(accent, el4, 0.88))).toBeGreaterThanOrEqual(4.5);
      });
    }
  }

  it("keeps the tokens the themes actually ship in step with the table above", () => {
    const [darkHex, darkFg] = PAIRS.dark.variants[DEFAULT_ACCENT];
    const [lightHex, lightFg] = PAIRS.light.variants[DEFAULT_ACCENT];

    const tokens = readFileSync(join(STYLES, "theme", "01-tokens.css"), "utf8");
    expect(tokens).toContain(`--lc-accent: ${darkHex}`);
    expect(tokens).toContain(`--lc-accent-fg: ${darkFg}`);

    const light = readFileSync(join(STYLES, "polish", "08-light.css"), "utf8");
    expect(light).toContain(`--lc-accent: ${lightHex}`);
    expect(light).toContain(`--lc-accent-fg: ${lightFg}`);
  });

  it("declares a variant block per accent in both themes", () => {
    const dark = readFileSync(join(STYLES, "theme", "15-accent-density.css"), "utf8");
    const light = readFileSync(join(STYLES, "polish", "08-light.css"), "utf8");
    for (const name of Object.keys(PAIRS.dark.variants)) {
      expect(dark).toContain(`body.lc-accent-${name} {`);
      expect(light).toContain(`body.lc-theme-light.lc-accent-${name} {`);
    }
    // No stragglers from the retired set.
    for (const retired of ["blue", "green", "amber", "rose"]) {
      expect(dark).not.toContain(`lc-accent-${retired}`);
      expect(light).not.toContain(`lc-accent-${retired}`);
    }
  });
});
