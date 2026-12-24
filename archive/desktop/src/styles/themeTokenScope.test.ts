// @vitest-environment node
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

/**
 * Guards where theme-dependent tokens are declared.
 *
 * A custom property resolves its `var()` references on the element that
 * *declares* it, not on the element that uses it. The light theme restates
 * `--el-*`, `--overlay-*`, `--edge-*`, `--fg-*` and `--status-*` on
 * `body.lc-theme-light`, so any token that dereferences one of those and is
 * declared on `:root` resolves against the **root's dark values** and keeps
 * them in light mode. Nothing about the rule looks wrong, the value is legal
 * and resolves, and no test that reads a single file can see it.
 *
 * This has shipped twice:
 *
 *   - the accent-derived tokens (`--accent-wash`, the focus ring, the syntax
 *     punctuation/comment colours), which left light-theme punctuation at
 *     2.69:1;
 *   - the `--surface-*` semantic aliases, which left `--surface-raised` at
 *     #232327 in light, so the changes-scope select, the run toolbar buttons
 *     and the open-external button painted dark blocks on a white page with
 *     near-invisible glyphs.
 *
 * The invariant: if a token dereferences something the light theme restates,
 * it must itself be declared somewhere that light can override — `body` or a
 * theme class — not on `:root` alone.
 */

const STYLES = __dirname;

/** Every stylesheet the app loads, in cascade order. */
function allCss(): string {
  const manifests = ["theme.css", "base.css", "motion.css"];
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
  for (const m of manifests) load(m);
  return seen.join("\n");
}

/** Custom properties declared under each selector, with their raw values. */
function declarationsBySelector(css: string): Map<string, Map<string, string[]>> {
  const stripped = css.replace(/\/\*[\s\S]*?\*\//g, "");
  const out = new Map<string, Map<string, string[]>>();
  for (const rule of stripped.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    const selector = rule[1].trim();
    for (const decl of rule[2].matchAll(/(--[\w-]+)\s*:\s*([^;]+)/g)) {
      if (!out.has(selector)) out.set(selector, new Map());
      const forSelector = out.get(selector)!;
      forSelector.set(decl[1], [...(forSelector.get(decl[1]) ?? []), decl[2].trim()]);
    }
  }
  return out;
}

describe("theme-dependent token scope", () => {
  const css = allCss();
  const bySelector = declarationsBySelector(css);

  /** Tokens the light theme gives its own value — the ones that must not be baked in. */
  const themed = new Set<string>();
  for (const [selector, decls] of bySelector) {
    if (/^body\.lc-theme-light$/.test(selector)) for (const name of decls.keys()) themed.add(name);
  }

  /** Tokens re-declared somewhere light can win over. */
  const rehomed = new Set<string>();
  for (const [selector, decls] of bySelector) {
    if (/^(body|body\.lc-[\w-]+)$/.test(selector)) for (const name of decls.keys()) rehomed.add(name);
  }

  it("has a light theme that restates the base ramps", () => {
    // Guards the guard: if this ever empties out, every assertion below passes
    // vacuously and the bug walks straight back in.
    expect(themed.size).toBeGreaterThan(20);
    for (const base of ["--el-0", "--el-3", "--fg-body", "--overlay-hover", "--status-error"]) {
      expect(themed).toContain(base);
    }
  });

  it("declares no :root token that dereferences a light-overridden token", () => {
    const offenders: string[] = [];
    for (const [selector, decls] of bySelector) {
      if (selector !== ":root") continue;
      for (const [name, values] of decls) {
        if (rehomed.has(name) || themed.has(name)) continue;
        for (const value of values) {
          const refs = [...value.matchAll(/var\(\s*(--[\w-]+)/g)].map((m) => m[1]);
          const stuck = refs.filter((r) => themed.has(r));
          if (stuck.length) {
            offenders.push(`:root { ${name}: ${value} } -> keeps dark ${stuck.join(", ")} in light`);
          }
        }
      }
    }
    expect(offenders).toEqual([]);
  });
});
