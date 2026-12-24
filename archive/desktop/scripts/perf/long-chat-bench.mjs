// Long-chat bench: renderer memory, DOM size and workspace-switch time for a
// very long chat, measured in the real Electron binary against the real built
// renderer (dist/), with the daemon replaced by scripts/perf/fakeBridge.js.
//
//   cd desktop && npx vite build
//   npm install --prefix /tmp/pwenv playwright      # once; not a repo dependency
//   PLAYWRIGHT=/tmp/pwenv/node_modules/playwright/index.mjs \
//     node scripts/perf/long-chat-bench.mjs [turns=2000] [runs=3]
//
// Each run launches a fresh Electron process and:
//   1. opens "short-chat" (so the workspace page is mounted),
//   2. switches to "long-chat" — cold: nothing of that thread is in the store,
//   3. switches away and back — warm: the thread is already in the store,
//   4. scrolls the timeline from bottom to top and records frame times,
//   5. reveals any history held behind "Show earlier messages",
//   6. opens "long-chat-2" so two long histories have been loaded.
// A switch is "done" when the last message of the target chat is on screen and
// two animation frames have passed, so long tasks that block paint are counted.
import { fileURLToPath } from "node:url";
import path from "node:path";

const here = path.dirname(fileURLToPath(import.meta.url));
const desk = path.resolve(here, "../..");
const { _electron: electron } = await import(
  process.env.PLAYWRIGHT ?? "/tmp/pwenv/node_modules/playwright/index.mjs"
);
const TURNS = Number(process.argv[2] ?? 2000);
const RUNS = Number(process.argv[3] ?? 3);
const RPC_DELAY_MS = Number(process.env.RPC_DELAY_MS ?? 0);

async function one() {
  const env = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith("ARCHDUCTOR_")));
  const app = await electron.launch({
    executablePath: `${desk}/node_modules/electron/dist/Electron.app/Contents/MacOS/Electron`,
    args: [`${here}/bench-main.cjs`],
    cwd: desk,
    env,
  });
  const page = await app.firstWindow();
  await page.addInitScript({ content: `window.__BENCH_CONFIG__ = ${JSON.stringify({ turns: TURNS, rpcDelayMs: RPC_DELAY_MS })};` });
  await page.addInitScript({ path: `${here}/fakeBridge.js` });
  page.on("pageerror", (e) => console.error("pageerror:", e.message));
  page.on("crash", () => console.error("renderer crashed"));
  page.on("console", (m) => m.type() === "error" && console.error("console:", m.text().slice(0, 300)));
  await page.goto(`file://${desk}/dist/index.html`);
  await page.waitForSelector(".row-name");

  await page.evaluate(() => {
    const rowFor = (label) =>
      [...document.querySelectorAll(".row-name")].find((e) => e.textContent.trim() === label);
    const raf = () => new Promise((r) => requestAnimationFrame(() => r()));
    // Time from the click until `marker` (the chat's last message) is painted
    // inside the timeline's viewport.
    window.__bench = {
      async switchTo(label, marker) {
        const t0 = performance.now();
        rowFor(label).click();
        for (;;) {
          await raf();
          const sc = document.querySelector(".chat-timeline-scroll");
          const el = sc && [...sc.querySelectorAll(".chat-agent-text")].findLast((e) => e.textContent.includes(marker));
          if (el) {
            const r = el.getBoundingClientRect();
            const v = sc.getBoundingClientRect();
            if (r.top < v.bottom && r.bottom > v.top) break;
          }
          if (performance.now() - t0 > 60000) return -1;
        }
        await raf();
        await raf();
        return performance.now() - t0;
      },
      async settle(ms = 600) {
        await new Promise((r) => setTimeout(r, ms));
      },
      dom() {
        const sc = document.querySelector(".chat-timeline-scroll");
        return {
          nodes: document.getElementsByTagName("*").length,
          timelineNodes: sc ? sc.getElementsByTagName("*").length : 0,
          rows: sc ? sc.querySelector(".chat-messages").children.length : 0,
          hiddenLabel: document.querySelector(".chat-timeline-reveal-older")?.textContent ?? null,
        };
      },
      heap() {
        window.gc?.();
        window.gc?.();
        return performance.memory.usedJSHeapSize;
      },
      // Scroll from the bottom to the top in fixed steps, one step a frame, and
      // record each frame's duration.
      async scrollFrames(step = 400) {
        const sc = document.querySelector(".chat-timeline-scroll");
        sc.scrollTop = sc.scrollHeight;
        await raf();
        const frames = [];
        let last = performance.now();
        for (let i = 0; i < 400 && sc.scrollTop > 0; i++) {
          sc.scrollTop -= step;
          await raf();
          const now = performance.now();
          frames.push(now - last);
          last = now;
        }
        frames.sort((a, b) => a - b);
        const q = (p) => frames[Math.min(frames.length - 1, Math.floor(frames.length * p))];
        sc.scrollTop = sc.scrollHeight;
        return { frames: frames.length, p50: q(0.5), p95: q(0.95), max: frames.at(-1) };
      },
      // Click "Show earlier messages" until the whole thread is reachable, or
      // until `budgetMs` runs out — on a build that reveals a page at a time
      // this can take minutes, which is itself the measurement.
      async revealAll(budgetMs = 180000) {
        const t0 = performance.now();
        let clicks = 0;
        let settled = true;
        for (;;) {
          const b = document.querySelector(".chat-timeline-reveal-older");
          if (!b) break;
          if (performance.now() - t0 > budgetMs) {
            settled = false;
            break;
          }
          b.click();
          clicks += 1;
          await raf();
          await raf();
          await new Promise((r) => setTimeout(r, 0));
        }
        return { clicks, ms: performance.now() - t0, settled };
      },
    };
  });

  const rendererRss = async () => {
    await page.evaluate(() => window.gc?.());
    const metrics = await app.evaluate(({ app }) => app.getAppMetrics());
    const tab = metrics.find((m) => m.type === "Tab");
    return tab ? tab.memory.workingSetSize * 1024 : null;
  };
  const cdp = await page.context().newCDPSession(page);
  const heapUsed = async () => {
    await cdp.send("HeapProfiler.collectGarbage");
    await cdp.send("HeapProfiler.collectGarbage");
    return (await cdp.send("Runtime.getHeapUsage")).usedSize;
  };
  const snap = async () => ({
    heap: await heapUsed(),
    rss: await rendererRss(),
    ...(await page.evaluate(() => window.__bench.dom())),
  });

  const out = {};
  try {
  out.baseline = { switchMs: await page.evaluate(() => window.__bench.switchTo("Short Chat", "END-OF-CHAT-short-chat")) };
  await page.evaluate(() => window.__bench.settle());
  Object.assign(out.baseline, await snap());

  out.cold = { switchMs: await page.evaluate(() => window.__bench.switchTo("Long Chat", "END-OF-CHAT-long-chat")) };
  await page.evaluate(() => window.__bench.settle());
  Object.assign(out.cold, await snap());

  await page.evaluate(() => window.__bench.switchTo("Short Chat", "END-OF-CHAT-short-chat"));
  await page.evaluate(() => window.__bench.settle());
  out.warm = { switchMs: await page.evaluate(() => window.__bench.switchTo("Long Chat", "END-OF-CHAT-long-chat")) };
  await page.evaluate(() => window.__bench.settle());
  Object.assign(out.warm, await snap());

  out.scroll = await page.evaluate(() => window.__bench.scrollFrames());

  // Only meaningful while history is withheld. Once the timeline is
  // virtualized and the retained window covers the thread, there is no reveal
  // control to click and these phases measure nothing.
  const withheld = await page.evaluate(() => window.__bench.dom().hiddenLabel != null);
  if (withheld) {
    out.revealAll = await page.evaluate(() => window.__bench.revealAll());
    await page.evaluate(() => window.__bench.settle(1500));
    Object.assign(out.revealAll, await snap());
    out.scrollAll = await page.evaluate(() => window.__bench.scrollFrames());
  }

  out.warmShort = { switchMs: await page.evaluate(() => window.__bench.switchTo("Short Chat", "END-OF-CHAT-short-chat")) };
  await page.evaluate(() => window.__bench.settle());
  Object.assign(out.warmShort, await snap());

  out.second = { switchMs: await page.evaluate(() => window.__bench.switchTo("Long Chat 2", "END-OF-CHAT-long-chat-2")) };
  await page.evaluate(() => window.__bench.settle());
  Object.assign(out.second, await snap());

  } catch (e) {
    console.error("phase aborted:", e.message.split("\n")[0]);
  }
  try {
    await app.close();
  } catch {}
  return out;
}

const MB = (b) => (b == null ? "-" : (b / 1048576).toFixed(1));
const results = [];
for (let i = 0; i < RUNS; i++) results.push(await one());
const median = (xs) => {
  const s = xs.filter((x) => typeof x === "number").sort((a, b) => a - b);
  return s.length ? s[Math.floor(s.length / 2)] : null;
};
const pick = (phase, key) => median(results.map((r) => r[phase]?.[key]));
console.log(`turns=${TURNS} runs=${RUNS} rpcDelayMs=${RPC_DELAY_MS} (medians)`);
for (const phase of ["baseline", "cold", "warm", "revealAll", "warmShort", "second"]) {
  console.log(
    `${phase.padEnd(9)} switch=${String(Math.round(pick(phase, "switchMs") ?? pick(phase, "ms") ?? 0)).padStart(6)}ms` +
      `  heap=${MB(pick(phase, "heap")).padStart(7)}MB  rss=${MB(pick(phase, "rss")).padStart(7)}MB` +
      `  dom=${String(pick(phase, "nodes")).padStart(7)}  timelineDom=${String(pick(phase, "timelineNodes")).padStart(7)}` +
      `  rows=${String(pick(phase, "rows")).padStart(6)}  hidden=${results[0][phase]?.hiddenLabel ?? "-"}`,
  );
}
for (const phase of ["scroll", "scrollAll"]) {
  console.log(
    `${phase.padEnd(9)} frames=${pick(phase, "frames")} p50=${pick(phase, "p50")?.toFixed(1)}ms p95=${pick(phase, "p95")?.toFixed(1)}ms max=${pick(phase, "max")?.toFixed(1)}ms`,
  );
}
console.log(`revealAll clicks=${pick("revealAll", "clicks")}`);
if (process.env.BENCH_JSON) console.log(JSON.stringify(results));
