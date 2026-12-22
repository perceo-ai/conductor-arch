// @vitest-environment node
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

/**
 * Guards three light-theme leftovers from the palette pass (#307).
 *
 * - The old GitHub-light `.lc-theme-light .hljs-*` remap outranked the new
 *   `.hljs-*` rules in syntax.css, so light code blocks never showed the new
 *   palette. Light gets its syntax colours from the `--syntax-*` tokens alone.
 * - The session failure banner moved onto --el-2 / --el-4 (white in light) but
 *   kept pale pink text and labels at 1.4-1.6:1.
 * - The window close button paired a fixed red fill with --fg-heading, which
 *   is near-black in light (2.8:1).
 */

const STYLES = __dirname;

/** Every stylesheet the app loads, in cascade order, comments stripped. */
function allCss(): string {
  const seen: string[] = [];
  const load = (file: string) => {
    const text = readFileSync(join(STYLES, file), "utf8");
    const dir = file.includes("/") ? file.slice(0, file.lastIndexOf("/") + 1) : "";
    for (const line of text.split("\n")) {
      const imported = /^\s*@import\s+"\.\/([^"]+)"/.exec(line);
      if (imported) load(dir + imported[1]);
      else seen.push(line);
    }
  };
  for (const manifest of ["theme.css", "base.css", "motion.css"]) load(manifest);
  return seen.join("\n").replace(/\/\*[\s\S]*?\*\//g, "");
}

function blocks(css: string): Array<{ selectors: string[]; body: string }> {
  return [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)].map((m) => ({
    selectors: m[1].split(",").map((s) => s.trim()),
    body: m[2],
  }));
}

/** The last `color:` a selector is given, in cascade order. */
function lastColor(css: string, selector: string): string | undefined {
  let found: string | undefined;
  for (const block of blocks(css)) {
    if (!block.selectors.includes(selector)) continue;
    const color = /(?:^|[;\s])color\s*:\s*([^;]+)/.exec(block.body);
    if (color) found = color[1].trim();
  }
  return found;
}

function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = Number.parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

describe("light theme leftovers", () => {
  const css = allCss();

  it("has no theme-scoped highlight.js colours left to shadow syntax.css", () => {
    const shadowing = blocks(css)
      .flatMap((block) => block.selectors)
      .filter((selector) => /lc-theme-light\b.*\.hljs-/.test(selector) || /lc-theme-light\s+\.hljs$/.test(selector));
    expect(shadowing).toEqual([]);
  });

  it("keeps the failure banner's message and button labels readable on white", () => {
    for (const selector of [
      "body.lc-theme-light .chat-error-banner-text",
      "body.lc-theme-light .chat-error-banner-btn",
    ]) {
      const color = lastColor(css, selector);
      expect(color, selector).toMatch(/^#[0-9a-f]{6}$/i);
      expect(contrast(color!, "#ffffff"), selector).toBeGreaterThanOrEqual(4.5);
    }
  });

  it("gives the close mark a fixed foreground that reads on its fixed red fill", () => {
    const color = lastColor(css, ".window-controls .chrome-button.close:hover");
    expect(color).toMatch(/^#[0-9a-f]{6}$/i);
    expect(contrast(color!, "#b91c1c")).toBeGreaterThanOrEqual(4.5);
  });
});
